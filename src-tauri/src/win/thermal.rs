use windows::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW,
};
use windows::core::w;

/// Windows' own thermal zones. No administrator needed, but only roughly
/// related to the CPU temperature.
pub struct ThermalZone {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
}

// The query is only ever used through one `&self` at a time by its owner.
unsafe impl Send for ThermalZone {}

impl ThermalZone {
    pub fn open() -> Option<Self> {
        unsafe {
            let mut zone = Self { query: PDH_HQUERY::default(), counter: PDH_HCOUNTER::default() };
            if PdhOpenQueryW(None, 0, &mut zone.query) != 0 {
                std::mem::forget(zone);
                return None;
            }
            let path = w!("\\Thermal Zone Information(*)\\Temperature");
            (PdhAddEnglishCounterW(zone.query, path, 0, &mut zone.counter) == 0).then_some(zone)
        }
    }

    pub fn hottest_c(&self) -> Option<f32> {
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }
            let (mut size, mut count) = (0u32, 0u32);
            if PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut size, &mut count, None) != PDH_MORE_DATA {
                return None;
            }
            // u64 storage keeps the items aligned; names follow in the same buffer.
            let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
            let items = buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            if PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut size, &mut count, Some(items)) != 0 {
                return None;
            }
            std::slice::from_raw_parts(items, count as usize)
                .iter()
                .filter(|i| i.FmtValue.CStatus == 0)
                .map(|i| (i.FmtValue.Anonymous.doubleValue - 273.15) as f32)
                .reduce(f32::max)
        }
    }
}

impl Drop for ThermalZone {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}
