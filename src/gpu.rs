 use std::collections::HashMap;
use std::ptr::null_mut;
use std::time::{Duration, Instant};

use nvml_wrapper::{enum_wrappers::device::TemperatureSensor, Nvml};
use windows::core::PCWSTR;
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_DESC1, DXGI_ADAPTER_FLAG_SOFTWARE,
};
use windows_sys::Wdk::Graphics::Direct3D::{
    D3DKMTCloseAdapter, D3DKMTOpenAdapterFromLuid, D3DKMTQueryAdapterInfo, D3DKMT_ADAPTERADDRESS,
    D3DKMT_CLOSEADAPTER, D3DKMT_OPENADAPTERFROMLUID, D3DKMT_QUERYADAPTERINFO,
    KMTQAITYPE_ADAPTERADDRESS,
};
use windows_sys::Win32::Foundation::LUID;
use windows_sys::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW, PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE_ITEM_W,
    PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
};

const GIB: f64 = (1u64 << 30) as f64;
const NVIDIA: u32 = 0x10de;
const REFRESH_ADAPTERS: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct AdapterId(u32, u32);

#[derive(Clone, Debug, Default)]
pub struct GpuInfo {
    pub id: AdapterId,
    pub name: String,
    pub usage: Option<f32>,
    pub temperature: Option<u32>,
    pub dedicated_used: Option<f64>,
    pub dedicated_total: f64,
    pub shared_used: Option<f64>,
    pub shared_total: f64,
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct PciAddress(u32, u32, u32);

fn pci_address(id: AdapterId) -> Option<PciAddress> {
    let mut open = D3DKMT_OPENADAPTERFROMLUID {
        AdapterLuid: LUID {
            HighPart: id.0 as i32,
            LowPart: id.1,
        },
        hAdapter: 0,
    };
    if unsafe { D3DKMTOpenAdapterFromLuid(&mut open) } != 0 {
        return None;
    }
    let mut address = D3DKMT_ADAPTERADDRESS::default();
    let status = unsafe {
        D3DKMTQueryAdapterInfo(&mut D3DKMT_QUERYADAPTERINFO {
            hAdapter: open.hAdapter,
            Type: KMTQAITYPE_ADAPTERADDRESS,
            pPrivateDriverData: (&mut address as *mut D3DKMT_ADAPTERADDRESS).cast(),
            PrivateDriverDataSize: std::mem::size_of_val(&address) as u32,
        })
    };
    unsafe {
        D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER {
            hAdapter: open.hAdapter,
        })
    };
    (status == 0
        && address.BusNumber <= 255
        && address.DeviceNumber < 32
        && address.FunctionNumber < 8)
        .then_some(PciAddress(
            address.BusNumber,
            address.DeviceNumber,
            address.FunctionNumber,
        ))
}

struct Adapter {
    info: GpuInfo,
    vendor: u32,
    device: u32,
    subsystem: u32,
    pci: Option<PciAddress>,
    aliases: Vec<AdapterId>,
    nvml_index: Option<u32>,
}

fn adapters(nvml: Option<&Nvml>) -> Vec<Adapter> {
    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
        return Vec::new();
    };
    let mut adapters: Vec<Adapter> = Vec::new();
    for index in 0.. {
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(index) }) else {
            break;
        };
        let mut desc = DXGI_ADAPTER_DESC1::default();
        if unsafe { adapter.GetDesc1(&mut desc) }.is_err()
            || desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0
        {
            continue;
        }
        let name_len = desc
            .Description
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(desc.Description.len());
        let id = AdapterId(desc.AdapterLuid.HighPart as u32, desc.AdapterLuid.LowPart);
        let pci = pci_address(id);
        if let Some(existing) = adapters.iter_mut().find(|gpu| {
            gpu.info.id == id || (pci.is_some() && gpu.pci == pci && gpu.vendor == desc.VendorId)
        }) {
            if existing.info.id != id && !existing.aliases.contains(&id) {
                existing.aliases.push(id);
            }
            continue;
        }
        adapters.push(Adapter {
            info: GpuInfo {
                id,
                name: String::from_utf16_lossy(&desc.Description[..name_len]),
                dedicated_total: desc.DedicatedVideoMemory as f64 / GIB,
                shared_total: desc.SharedSystemMemory as f64 / GIB,
                ..GpuInfo::default()
            },
            vendor: desc.VendorId,
            device: desc.DeviceId,
            subsystem: desc.SubSysId,
            pci,
            aliases: Vec::new(),
            nvml_index: None,
        });
    }

    if let Some(nvml) = nvml {
        let devices: Vec<_> = (0..nvml.device_count().unwrap_or(0))
            .filter_map(|index| {
                let device = nvml.device_by_index(index).ok()?;
                let pci = device.pci_info().ok().and_then(|info| {
                    let function = info.bus_id.rsplit_once('.')?.1.parse().ok()?;
                    (info.domain == 0).then_some(PciAddress(info.bus, info.device, function))
                });
                Some((index, device.name().ok()?, pci))
            })
            .collect();
        let mut candidates: Vec<_> = adapters
            .iter()
            .map(|adapter| {
                if adapter.vendor != NVIDIA {
                    return None;
                }
                devices
                    .iter()
                    .find(|(_, _, pci)| pci.is_some() && *pci == adapter.pci)
                    .map(|(index, _, _)| *index)
            })
            .collect();
        for (index, name, pci) in &devices {
            if candidates.contains(&Some(*index))
                || devices
                    .iter()
                    .filter(|(_, other, _)| other.eq_ignore_ascii_case(name))
                    .count()
                    != 1
            {
                continue;
            }
            if let Some((position, _)) = adapters.iter().enumerate().find(|(position, adapter)| {
                adapter.vendor == NVIDIA
                    && candidates[*position].is_none()
                    && (pci.is_none() || adapter.pci.is_none())
                    && adapter.info.name.eq_ignore_ascii_case(name)
            }) {
                candidates[position] = Some(*index);
            }
        }
        for (adapter, index) in adapters.iter_mut().zip(candidates) {
            adapter.nvml_index = index;
        }
        merge_nvidia_render_aliases(&mut adapters);
    }
    adapters
}

fn merge_nvidia_render_aliases(adapters: &mut Vec<Adapter>) {
    let mut index = 0;
    while index < adapters.len() {
        let alias = &adapters[index];
        let mut matches = adapters.iter().enumerate().filter(|(_, physical)| {
            physical.pci.is_some()
                && physical.nvml_index.is_some()
                && physical.vendor == alias.vendor
                && physical.device == alias.device
                && physical.subsystem == alias.subsystem
                && physical.info.name == alias.info.name
                && physical.info.dedicated_total == alias.info.dedicated_total
        });
        if alias.pci.is_none() && alias.nvml_index.is_none() {
            if let Some((physical, _)) = matches.next() {
                if matches.next().is_none() {
                    let alias = adapters.remove(index);
                    let destination = if physical > index {
                        physical - 1
                    } else {
                        physical
                    };
                    adapters[destination].aliases.push(alias.info.id);
                    adapters[destination].aliases.extend(alias.aliases);
                    continue;
                }
            }
        }
        index += 1;
    }
}

struct Counters {
    query: PDH_HQUERY,
    engine: PDH_HCOUNTER,
    dedicated: PDH_HCOUNTER,
    shared: PDH_HCOUNTER,
}

impl Counters {
    fn new() -> Option<Self> {
        let mut query = null_mut();
        if unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut query) } != 0 {
            return None;
        }
        let result = Self {
            query,
            engine: Self::add(query, r"\GPU Engine(*)\Utilization Percentage"),
            dedicated: Self::add(query, r"\GPU Adapter Memory(*)\Dedicated Usage"),
            shared: Self::add(query, r"\GPU Adapter Memory(*)\Shared Usage"),
        };
        unsafe { PdhCollectQueryData(query) };
        Some(result)
    }

    fn add(query: PDH_HQUERY, path: &str) -> PDH_HCOUNTER {
        let path: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
        let mut counter = null_mut();
        if unsafe { PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counter) } == 0 {
            counter
        } else {
            null_mut()
        }
    }
}

impl Drop for Counters {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

fn visit_counter(counter: PDH_HCOUNTER, mut visit: impl FnMut(&str, f64)) {
    if counter.is_null() {
        return;
    }
    let mut bytes = 0;
    let mut count = 0;
    let mut status = unsafe {
        PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, null_mut())
    };
    for _ in 0..3 {
        if status != PDH_MORE_DATA || bytes == 0 || bytes > 16 * 1024 * 1024 {
            return;
        }
        let mut buffer = vec![
            PDH_FMT_COUNTERVALUE_ITEM_W::default();
            (bytes as usize)
                .div_ceil(std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>())
        ];
        status = unsafe {
            PdhGetFormattedCounterArrayW(
                counter,
                PDH_FMT_DOUBLE,
                &mut bytes,
                &mut count,
                buffer.as_mut_ptr(),
            )
        };
        if status == 0 {
            for item in buffer.iter().take(count as usize) {
                if !matches!(
                    item.FmtValue.CStatus,
                    PDH_CSTATUS_NEW_DATA | PDH_CSTATUS_VALID_DATA
                ) || item.szName.is_null()
                {
                    continue;
                }
                if let Ok(name) = unsafe { PCWSTR(item.szName).to_string() } {
                    let value = unsafe { item.FmtValue.Anonymous.doubleValue };
                    if value.is_finite() && value >= 0.0 {
                        visit(&name, value);
                    }
                }
            }
            return;
        }
    }
}

fn parse_instance(name: &str) -> Option<(AdapterId, u32, Option<u32>)> {
    let (_, instance) = name.split_once("luid_")?;
    let mut parts = instance.split('_');
    let mut hex = || u32::from_str_radix(parts.next()?.strip_prefix("0x")?, 16).ok();
    let id = AdapterId(hex()?, hex()?);
    if parts.next()? != "phys" {
        return None;
    }
    let physical = parts.next()?.parse().ok()?;
    let engine = match parts.next() {
        Some("eng") => Some(parts.next()?.parse().ok()?),
        _ => None,
    };
    Some((id, physical, engine))
}

#[derive(Default)]
struct Measurements {
    engines: HashMap<(AdapterId, u32, u32), f64>,
    dedicated: HashMap<AdapterId, f64>,
    shared: HashMap<AdapterId, f64>,
}

impl Measurements {
    fn add_engine(&mut self, name: &str, value: f64) {
        if let Some((id, physical, Some(engine))) = parse_instance(name) {
            *self.engines.entry((id, physical, engine)).or_default() += value;
        }
    }

    fn usage(&self, id: AdapterId) -> Option<f32> {
        self.engines
            .iter()
            .filter(|((adapter, _, _), _)| *adapter == id)
            .map(|(_, &value)| value)
            .reduce(f64::max)
            .map(|value| value.min(100.0) as f32)
    }
}

fn add_memory(memory: &mut HashMap<AdapterId, f64>, name: &str, value: f64) {
    if let Some((id, _, _)) = parse_instance(name) {
        *memory.entry(id).or_default() += value / GIB;
    }
}

pub struct GpuMonitor {
    nvml: Option<Nvml>,
    counters: Option<Counters>,
    adapters: Vec<Adapter>,
    refresh_at: Instant,
}

impl GpuMonitor {
    pub fn new() -> Self {
        let nvml = crate::sysutil::system_path("nvml.dll")
            .ok()
            .and_then(|path| Nvml::builder().lib_path(path.as_os_str()).init().ok())
            .or_else(|| {
                let path = crate::sysutil::program_files().ok()?.join(r"NVIDIA Corporation\NVSMI\nvml.dll");
                Nvml::builder().lib_path(path.as_os_str()).init().ok()
            });
        Self {
            adapters: adapters(nvml.as_ref()),
            nvml,
            counters: Counters::new(),
            refresh_at: Instant::now() + REFRESH_ADAPTERS,
        }
    }

    pub fn sample(&mut self, now: Instant) -> Vec<GpuInfo> {
        if now >= self.refresh_at {
            self.adapters = adapters(self.nvml.as_ref());
            self.refresh_at = now + REFRESH_ADAPTERS;
        }
        let mut measurements = Measurements::default();
        if let Some(counters) = &self.counters {
            if unsafe { PdhCollectQueryData(counters.query) } == 0 {
                visit_counter(counters.engine, |name, value| {
                    measurements.add_engine(name, value)
                });
                visit_counter(counters.dedicated, |name, value| {
                    add_memory(&mut measurements.dedicated, name, value)
                });
                visit_counter(counters.shared, |name, value| {
                    add_memory(&mut measurements.shared, name, value)
                });
            }
        }

        self.adapters
            .iter()
            .map(|adapter| {
                let mut info = adapter.info.clone();
                let ids = || std::iter::once(info.id).chain(adapter.aliases.iter().copied());
                info.usage = ids()
                    .filter_map(|id| measurements.usage(id))
                    .reduce(f32::max);
                info.dedicated_used = ids()
                    .filter_map(|id| measurements.dedicated.get(&id).copied())
                    .reduce(f64::max);
                info.shared_used = ids()
                    .filter_map(|id| measurements.shared.get(&id).copied())
                    .reduce(f64::max);
                if let Some(device) = self
                    .nvml
                    .as_ref()
                    .zip(adapter.nvml_index)
                    .and_then(|(nvml, index)| nvml.device_by_index(index).ok())
                {
                    info.temperature = device.temperature(TemperatureSensor::Gpu).ok();
                    if info.usage.is_none() {
                        info.usage = device
                            .utilization_rates()
                            .ok()
                            .map(|usage| usage.gpu as f32);
                    }
                    if info.dedicated_used.is_none() {
                        if let Ok(memory) = device.memory_info() {
                            info.dedicated_used = Some(memory.used as f64 / GIB);
                            info.dedicated_total = memory.total as f64 / GIB;
                        }
                    }
                }
                info
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_a_render_alias_only_when_one_physical_match_is_known() {
        let adapter = |id, pci, nvml_index| Adapter {
            info: GpuInfo {
                id: AdapterId(0, id),
                name: "Same model".into(),
                dedicated_total: 6.0,
                ..Default::default()
            },
            vendor: NVIDIA,
            device: 1,
            subsystem: 2,
            pci,
            aliases: Vec::new(),
            nvml_index,
        };
        let mut one = vec![
            adapter(1, None, None),
            adapter(2, Some(PciAddress(1, 0, 0)), Some(0)),
        ];
        merge_nvidia_render_aliases(&mut one);
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].info.id, AdapterId(0, 2));
        assert_eq!(one[0].aliases, [AdapterId(0, 1)]);

        let mut two = vec![
            adapter(1, None, None),
            adapter(2, Some(PciAddress(1, 0, 0)), Some(0)),
            adapter(3, Some(PciAddress(2, 0, 0)), Some(1)),
        ];
        merge_nvidia_render_aliases(&mut two);
        assert_eq!(two.len(), 3);
    }

    #[test]
    fn groups_engine_activity_by_adapter_and_physical_engine() {
        let mut data = Measurements::default();
        for (instance, value) in [
            (
                "pid_1_luid_0x00000000_0x0000aa01_phys_0_eng_0_engtype_3D",
                35.0,
            ),
            (
                "pid_2_luid_0x00000000_0x0000aa01_phys_0_eng_0_engtype_3D",
                28.0,
            ),
            (
                "pid_2_luid_0x00000000_0x0000aa01_phys_1_eng_0_engtype_3D",
                41.0,
            ),
            (
                "pid_2_luid_0x00000000_0x0000aa02_phys_0_eng_0_engtype_Copy",
                15.0,
            ),
            ("invalid", 99.0),
        ] {
            data.add_engine(instance, value);
        }
        assert_eq!(data.usage(AdapterId(0, 0xaa01)), Some(63.0));
        assert_eq!(data.usage(AdapterId(0, 0xaa02)), Some(15.0));
        assert_eq!(data.usage(AdapterId(0, 0xaa03)), None);
        add_memory(&mut data.shared, "luid_0x00000000_0x0000aa01_phys_0", GIB);
        assert_eq!(data.shared[&AdapterId(0, 0xaa01)], 1.0);
    }
}
