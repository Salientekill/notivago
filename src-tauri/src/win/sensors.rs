//! Disk and battery temperatures, without administrator rights.

use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_List_SizeW, CM_Get_Device_Interface_ListW, CR_SUCCESS,
};
use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, HANDLE};
use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    IOCTL_STORAGE_QUERY_PROPERTY, STORAGE_PROPERTY_QUERY, STORAGE_TEMPERATURE_DATA_DESCRIPTOR, STORAGE_TEMPERATURE_INFO,
    StorageDeviceTemperatureProperty,
};
use windows::Win32::System::Power::{
    BATTERY_QUERY_INFORMATION, BatteryTemperature, GUID_DEVICE_BATTERY, IOCTL_BATTERY_QUERY_INFORMATION, IOCTL_BATTERY_QUERY_TAG,
};
use windows::core::{HSTRING, PCWSTR};

struct Device(HANDLE);

impl Device {
    fn open(path: &HSTRING, access: u32) -> Option<Self> {
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
        unsafe { CreateFileW(path, access, share, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) }.ok().map(Self)
    }

    /// What the device leaves out of its answer stays zero.
    fn ask<I, O: Copy + Default>(&self, code: u32, input: &I) -> Option<O> {
        let (mut output, mut size) = (O::default(), 0);
        let input = (&raw const *input).cast();
        // SAFETY: both pointers are valid for the sizes given, and every `O`
        // used here is plain numbers.
        unsafe {
            DeviceIoControl(self.0, code, Some(input), size_of::<I>() as u32, Some((&raw mut output).cast()), size_of::<O>() as u32, Some(&mut size), None)
        }
        .ok()?;
        (size > 0).then_some(output)
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// With room for every sensor of the disk: Windows refuses a smaller one.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct DiskAnswer {
    first: STORAGE_TEMPERATURE_DATA_DESCRIPTOR,
    others: [STORAGE_TEMPERATURE_INFO; 15],
}

/// The disk Windows is on. Its first sensor speaks for the whole disk.
pub fn disk_c() -> Option<f32> {
    let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    let disk = Device::open(&HSTRING::from(format!(r"\\.\{drive}")), 0)?;
    let query = STORAGE_PROPERTY_QUERY { PropertyId: StorageDeviceTemperatureProperty, ..Default::default() };
    let answer: DiskAnswer = disk.ask(IOCTL_STORAGE_QUERY_PROPERTY, &query)?;
    (answer.first.InfoCount > 0).then_some(answer.first.TemperatureInfo[0].Temperature as f32)
}

/// Most batteries do not tell.
pub fn battery_c() -> Option<f32> {
    batteries().iter().filter_map(|path| {
        let battery = Device::open(path, GENERIC_READ.0)?;
        let tag: u32 = battery.ask(IOCTL_BATTERY_QUERY_TAG, &0u32)?;
        let query = BATTERY_QUERY_INFORMATION { BatteryTag: tag, InformationLevel: BatteryTemperature, AtRate: 0 };
        battery.ask(IOCTL_BATTERY_QUERY_INFORMATION, &query).map(from_kelvin)
    }).reduce(f32::max)
}

fn batteries() -> Vec<HSTRING> {
    let mut size = 0;
    let class = &GUID_DEVICE_BATTERY;
    unsafe {
        if CM_Get_Device_Interface_List_SizeW(&mut size, class, PCWSTR::null(), CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS {
            return vec![];
        }
        let mut names = vec![0u16; size as usize];
        if CM_Get_Device_Interface_ListW(class, PCWSTR::null(), &mut names, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS {
            return vec![];
        }
        names.split(|c| *c == 0).filter(|name| !name.is_empty()).map(HSTRING::from_wide).collect()
    }
}

fn from_kelvin(tenths: u32) -> f32 {
    tenths as f32 / 10.0 - 273.15
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_counts_battery_heat_in_tenths_of_a_kelvin() {
        assert!((from_kelvin(3042) - 31.05).abs() < 0.01);
    }

    /// Only for a computer whose disk has the sensor: virtual ones do not.
    #[test]
    #[ignore]
    fn reads_the_disk_of_this_computer() {
        println!("disk {:?}, battery {:?}", disk_c(), battery_c());
        assert!((10.0..90.0).contains(&disk_c().unwrap()));
    }
}
