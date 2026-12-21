use std::ptr::null_mut;

use windows::core::PCWSTR;
use windows_sys::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW, PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE_ITEM_W,
    PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
};

pub struct Query(PDH_HQUERY);

impl Query {
    pub fn new() -> Option<Self> {
        let mut query = null_mut();
        if unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut query) } == 0 {
            Some(Self(query))
        } else {
            None
        }
    }

    pub fn add(&self, path: &str) -> PDH_HCOUNTER {
        let path: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
        let mut counter = null_mut();
        if unsafe { PdhAddEnglishCounterW(self.0, path.as_ptr(), 0, &mut counter) } == 0 {
            counter
        } else {
            null_mut()
        }
    }

    pub fn collect(&self) -> bool {
        unsafe { PdhCollectQueryData(self.0) == 0 }
    }
}

impl Drop for Query {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.0) };
    }
}

pub fn visit(counter: PDH_HCOUNTER, mut visit: impl FnMut(&str, Option<f64>)) -> bool {
    if counter.is_null() {
        return false;
    }
    let mut bytes = 0;
    let mut count = 0;
    let mut status = unsafe {
        PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, null_mut())
    };
    for _ in 0..3 {
        if status != PDH_MORE_DATA || bytes == 0 || bytes > 16 * 1024 * 1024 {
            return false;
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
                if item.szName.is_null() {
                    continue;
                }
                if let Ok(name) = unsafe { PCWSTR(item.szName).to_string() } {
                    let value = unsafe { item.FmtValue.Anonymous.doubleValue };
                    let valid = matches!(
                        item.FmtValue.CStatus,
                        PDH_CSTATUS_NEW_DATA | PDH_CSTATUS_VALID_DATA
                    ) && value.is_finite()
                        && value >= 0.0;
                    visit(&name, valid.then_some(value));
                }
            }
            return true;
        }
    }
    false
}
