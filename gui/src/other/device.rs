use super::{GearDevices, Scan, name_of};
use steelmc_common::Json;
use steelmc_devices::definitions::{Covered, DEDICATED, Definitions, catalog};
use steelmc_devices::gear::{Gear, remembered};
use steelmc_devices::polling;
use steelmc_devices::scan::{Found, report, report_url, report_url_with, scan};
use steelmc_devices::{Error, System};
use steelmc_hid::Hidraw;

pub struct Steelmc {
    system: System,
    definitions: Definitions,
    found: Vec<Found>,
}

impl Steelmc {
    pub fn new() -> Steelmc {
        Steelmc { system: System::here(), definitions: Definitions::load(), found: Vec::new() }
    }

    fn open(&self, pid: &str) -> Result<(Gear<'_, Hidraw>, Covered<'_>), Error> {
        let covered = self
            .definitions
            .find(pid)
            .ok_or_else(|| Error::Message(format!("No definition here covers the product {pid}.")))?;
        Ok((Gear::open(pid, covered, &self.system, Hidraw::open, std::thread::sleep)?, covered))
    }
}

pub fn elsewhere(kind: &str) -> Option<String> {
    let definitions = Definitions::load();
    elsewhere_among(&scan(&System::here().usb, &catalog(), &definitions), &definitions, kind)
}

fn elsewhere_among(found: &[Found], definitions: &Definitions, kind: &str) -> Option<String> {
    let of_kind = || found.iter().filter(|f| f.info.get("kind").and_then(Json::as_str) == Some(kind));
    // one with its own tab may only be asleep, and the tab's own message says so
    if of_kind().any(|f| DEDICATED.contains(&f.pid().as_str())) {
        return None;
    }
    of_kind().find(|f| definitions.find(&f.pid()).is_some()).map(|f| name_of(&f.info))
}

impl Default for Steelmc {
    fn default() -> Steelmc {
        Steelmc::new()
    }
}

pub fn last_set(pid: &str) -> Json {
    remembered(&System::here().remembered, pid)
}

impl GearDevices for Steelmc {
    fn scan(&mut self) -> Result<Scan, Error> {
        let all = scan(&self.system.usb, &catalog(), &self.definitions);
        self.found = all.into_iter().filter(|f| f.info.get("part") != Some(&Json::from("bootloader"))).collect();
        let covered = self.definitions.covered().map(|(pid, c)| (pid.to_owned(), c.family.clone(), c.product.clone()));
        Ok((self.found.iter().map(|f| f.info.clone()).collect(), covered.collect()))
    }

    fn status(&mut self, pid: &str) -> Result<Json, Error> {
        let (mut gear, covered) = self.open(pid)?;
        Ok(Json::obj([
            ("status", gear.status(covered.product)?),
            ("battery", gear.battery()?),
            ("firmware", gear.firmware()?),
        ]))
    }

    fn set(&mut self, pid: &str, name: &str, value: Option<&str>) -> Result<(), Error> {
        self.open(pid)?.0.set(name, value).map(|_| ())
    }

    fn apply(&mut self, pid: &str, name: &str, value: Option<&str>) -> Result<(), Error> {
        self.open(pid)?.0.apply(name, value).map(|_| ())
    }

    fn save(&mut self, pid: &str) -> Result<(), Error> {
        self.open(pid)?.0.save()
    }

    fn report_url(&mut self, found: &Json) -> Result<String, Error> {
        let device = self.found(found)?;
        let text = report(device, &remembered(&self.system.remembered, &device.pid()), &self.system);
        Ok(report_url(device, &text))
    }

    fn check_report_url(&mut self, found: &Json, tried: &str) -> Result<String, Error> {
        let device = self.found(found)?;
        let text = report(device, &remembered(&self.system.remembered, &device.pid()), &self.system);
        Ok(report_url_with(device, Some(tried), &text))
    }

    fn measure_polling(&mut self, pid: &str) -> Result<u32, Error> {
        polling::measure(pid, polling::LONG_ENOUGH)
    }
}

impl Steelmc {
    fn found(&self, found: &Json) -> Result<&Found, Error> {
        self.found
            .iter()
            .find(|f| f.info == *found)
            .ok_or_else(|| Error::Message("That device is gone: press Look again.".to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::{Definitions, catalog, elsewhere_among, scan};

    fn plugged_in(products: &[(&str, &str)]) -> Vec<super::Found> {
        let usb = std::env::temp_dir().join(format!("steelmc-elsewhere-{}-{}", std::process::id(), products.len()));
        let _ = std::fs::remove_dir_all(&usb);
        for (i, (pid, name)) in products.iter().enumerate() {
            let device = usb.join(format!("1-{i}"));
            std::fs::create_dir_all(&device).unwrap();
            for (file, text) in [("idVendor", "1038"), ("idProduct", pid), ("product", name)] {
                std::fs::write(device.join(file), text).unwrap();
            }
        }
        let found = scan(&usb, &catalog(), &Definitions::load());
        std::fs::remove_dir_all(&usb).unwrap();
        found
    }

    #[test]
    fn a_tab_names_the_device_set_on_the_other_devices_tab() {
        let definitions = Definitions::load();
        let aerox5 = ("1854", "SteelSeries Aerox 5 Wireless");
        let found = plugged_in(&[aerox5, ("1632", "Apex Pro TKL Wireless")]);
        let elsewhere = |kind| elsewhere_among(&found, &definitions, kind);
        assert_eq!(elsewhere("mouse").as_deref(), Some("SteelSeries Aerox 5 Wireless"));
        assert_eq!(elsewhere("keyboard").as_deref(), Some("Apex Pro TKL Wireless"));
        assert_eq!(elsewhere("headset"), None);

        let with_its_own_tab = plugged_in(&[aerox5, ("1858", "SteelSeries Aerox 9 Wireless"), ("1632", "Apex")]);
        assert_eq!(elsewhere_among(&with_its_own_tab, &definitions, "mouse"), None);
    }
}
