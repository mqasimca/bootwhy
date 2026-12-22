use serde::Serialize;
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::Path,
};

#[derive(Serialize)]
pub struct Hardware {
    cpu_vendor: &'static str,
    display_controllers: BTreeMap<&'static str, usize>,
    nvme_controllers: usize,
    unreadable_devices: usize,
}

pub fn detect(cpu: &Path, pci: &Path) -> io::Result<Hardware> {
    let cpu_vendor = fs::read_to_string(cpu)
        .unwrap_or_default()
        .lines()
        .filter_map(|s| s.split_once(':'))
        .find(|(key, _)| key.trim() == "vendor_id")
        .map(|(_, value)| match value.trim() {
            "AuthenticAMD" => "AMD",
            "GenuineIntel" => "Intel",
            _ => "Other",
        })
        .unwrap_or("Unknown");
    let mut h = Hardware {
        cpu_vendor,
        display_controllers: BTreeMap::new(),
        nvme_controllers: 0,
        unreadable_devices: 0,
    };
    for entry in fs::read_dir(pci)? {
        let path = entry?.path();
        let Ok(class) = fs::read_to_string(path.join("class")) else {
            h.unreadable_devices += 1;
            continue;
        };
        if class.starts_with("0x03") {
            let vendor = fs::read_to_string(path.join("vendor")).unwrap_or_default();
            let label = match vendor.trim() {
                "0x10de" => "NVIDIA",
                "0x1002" => "AMD",
                "0x8086" => "Intel",
                "" => "Unknown",
                _ => "Other",
            };
            *h.display_controllers.entry(label).or_default() += 1;
        } else if class.starts_with("0x0108") {
            h.nvme_controllers += 1;
        }
    }
    Ok(h)
}

impl Hardware {
    pub fn render(&self, mut out: impl Write) -> io::Result<()> {
        writeln!(out, "CPU vendor         {}", self.cpu_vendor)?;
        writeln!(out, "NVMe controllers   {}", self.nvme_controllers)?;
        writeln!(out, "Display controllers")?;
        if self.display_controllers.is_empty() {
            writeln!(out, "  None detected")?;
        }
        for (vendor, count) in &self.display_controllers {
            writeln!(out, "  {vendor:<16} {count}")?;
        }
        if self.unreadable_devices > 0 {
            writeln!(out, "Unreadable PCI devices  {}", self.unreadable_devices)?;
        }
        Ok(())
    }
}

pub fn local() -> Result<Hardware, &'static str> {
    detect(
        Path::new("/proc/cpuinfo"),
        Path::new("/sys/bus/pci/devices"),
    )
    .map_err(|_| "cannot read PCI inventory")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inventory_uses_only_known_labels() -> io::Result<()> {
        let d = std::env::temp_dir().join(format!("bootwhy-pci-{}", std::process::id()));
        fs::create_dir(&d)?;
        fs::create_dir(d.join("pci"))?;
        fs::write(
            d.join("cpu"),
            "vendor_id : GenuineIntel\nserial : PRIVATE_MARKER",
        )?;
        for (slot, class, vendor) in [
            ("a", "0x030000", "0x10de"),
            ("b", "0x030200", "0x1002"),
            ("c", "0x010802", "PRIVATE_MARKER"),
        ] {
            let dir = d.join("pci").join(slot);
            fs::create_dir(&dir)?;
            fs::write(dir.join("class"), class)?;
            fs::write(dir.join("vendor"), vendor)?;
        }
        let h = detect(&d.join("cpu"), &d.join("pci"))?;
        fs::remove_dir_all(d)?;
        assert_eq!(h.cpu_vendor, "Intel");
        assert_eq!(h.nvme_controllers, 1);
        assert_eq!(h.display_controllers.len(), 2);
        assert!(!serde_json::to_string(&h)?.contains("PRIVATE_MARKER"));
        Ok(())
    }
}
