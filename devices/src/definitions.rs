//! The device definitions in families/ and the catalog of every SteelSeries product, built into the program.

use steelmc_common::Json;

/// families/*.json, in name order, as Python's sorted glob reads them.
const FAMILIES: [(&str, &str); 5] = [
    ("extras.json", include_str!("../families/extras.json")),
    ("headsets.json", include_str!("../families/headsets.json")),
    ("keyboards.json", include_str!("../families/keyboards.json")),
    ("mice.json", include_str!("../families/mice.json")),
    ("mousepads.json", include_str!("../families/mousepads.json")),
];
const CATALOG: &str = include_str!("../catalog.json");

/// Products a dedicated tool here handles. The general definitions never take over from them.
pub const DEDICATED: [&str; 9] = ["1640", "1610", "1614", "1858", "185a", "1874", "1876", "12c2", "12c4"];

/// One product a definition covers: its family's settings and commands, and the product's own details.
#[derive(Clone, Copy, Debug)]
pub struct Covered<'a> {
    pub family: &'a Json,
    pub product: &'a Json,
}

impl Covered<'_> {
    pub fn name(&self) -> String {
        self.product.get("name").map(Json::py_str).unwrap_or_default()
    }

    /// Whether an owner's report covered this setting: the product was tried on a real one, and the setting isn't
    /// marked `untried` (one added after the report).
    pub fn tried(&self, setting: &str) -> bool {
        let added_since = self.family.get("settings").and_then(|s| s.get(setting)).and_then(|s| s.get("untried"));
        self.product.get("tested_in").is_some_and(Json::truthy) && !added_since.is_some_and(Json::truthy)
    }

    pub fn saves(&self, setting: &str) -> bool {
        self.setting(setting).is_some_and(saves_itself)
    }

    pub fn never_saves(&self, setting: &str) -> bool {
        self.setting(setting).is_some_and(never_saved)
    }

    fn setting(&self, name: &str) -> Option<&Json> {
        self.family.get("settings").and_then(|s| s.get(name))
    }

    /// What was added since the product was tried on a real one, as each setting's `untried` names it.
    pub fn untried(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for (_, spec) in self.family.get("settings").and_then(Json::as_obj).unwrap_or_default() {
            if let Some(name) = spec.get("untried").and_then(Json::as_str).filter(|n| !names.iter().any(|m| m == n)) {
                names.push(name.to_owned());
            }
        }
        names
    }
}

pub fn saves_itself(spec: &Json) -> bool {
    spec.get("saves").is_some_and(Json::truthy)
}

pub fn never_saved(spec: &Json) -> bool {
    spec.get("unsaved").is_some_and(Json::truthy)
}

/// Every definition, read once.
#[derive(Debug)]
pub struct Definitions {
    families: Vec<Json>,
    /// (product ID, family index, product), where a later definition of a product replaces an earlier one in place.
    products: Vec<(String, usize, Json)>,
}

impl Definitions {
    pub fn load() -> Definitions {
        let mut families = Vec::new();
        let mut products: Vec<(String, usize, Json)> = Vec::new();
        for (name, text) in FAMILIES {
            let file = Json::parse(text).unwrap_or_else(|e| panic!("families/{name}: {e}"));
            for family in file.get("families").and_then(Json::as_list).unwrap_or_default() {
                let index = families.len();
                families.push(family.clone());
                for (pid, product) in family.get("products").and_then(Json::as_obj).unwrap_or_default() {
                    match products.iter_mut().find(|(p, ..)| p == pid) {
                        Some(entry) => *entry = (pid.clone(), index, product.clone()),
                        None => products.push((pid.clone(), index, product.clone())),
                    }
                }
            }
        }
        Definitions { families, products }
    }

    /// Every product a definition covers, dedicated tools' included, in definition order.
    pub fn all(&self) -> impl Iterator<Item = (&str, Covered<'_>)> {
        self.products
            .iter()
            .map(|(pid, family, product)| (pid.as_str(), Covered { family: &self.families[*family], product }))
    }

    /// The products this tool handles: every one a definition covers, except the dedicated tools'.
    pub fn covered(&self) -> impl Iterator<Item = (&str, Covered<'_>)> {
        self.all().filter(|(pid, _)| !DEDICATED.contains(pid))
    }

    pub fn find(&self, pid: &str) -> Option<Covered<'_>> {
        self.covered().find(|(p, _)| *p == pid).map(|(_, c)| c)
    }
}

/// The catalog's devices, by product ID.
pub fn catalog() -> Json {
    let file = Json::parse(CATALOG).unwrap_or_else(|e| panic!("catalog.json: {e}"));
    file.get("devices").cloned().unwrap_or(Json::Obj(Vec::new()))
}

#[cfg(test)]
mod tests {
    use super::{DEDICATED, Definitions, FAMILIES, catalog};

    #[test]
    fn every_definition_file_is_built_in() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("families");
        let mut files: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter(|n| std::path::Path::new(n).extension().is_some_and(|e| e == "json"))
            .collect();
        files.sort();
        assert_eq!(files, FAMILIES.map(|(name, _)| name));
    }

    #[test]
    fn every_product_is_in_the_catalog() {
        let (definitions, catalog) = (Definitions::load(), catalog());
        let missing: Vec<&str> = definitions.all().map(|(pid, _)| pid).filter(|p| catalog.get(p).is_none()).collect();
        assert!(missing.is_empty(), "{missing:?}");
        assert!(definitions.find("1824").is_some(), "the Rival 3");
        assert!(DEDICATED.iter().all(|p| definitions.find(p).is_none()));
    }
}
