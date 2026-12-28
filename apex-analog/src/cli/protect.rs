use super::settings::{fitted, list, read_back_wrong};
use super::{Context, OnOff, keys_count};
use crate::keyboard::{PerKey, Protection};
use crate::{Error, Keys};
use steelmc_common::{Json, float_repr, py_round};

pub struct Wanted<'a> {
    pub keys: Option<&'a str>,
    pub state: Option<OnOff>,
    pub deeper_mm: Option<f64>,
    pub ms: Option<u32>,
}

pub fn protect(ctx: &mut Context, wanted: &Wanted, json: bool) -> Result<i32, Error> {
    let changes_keys = wanted.state.is_some() || wanted.deeper_mm.is_some();
    if wanted.keys.is_some() && !changes_keys {
        return Err(Error::Invalid(
            "Say on or off too, like: apex-analog protect WASD on, or give --deeper".to_owned(),
        ));
    }
    if wanted.keys.is_none() && changes_keys {
        return Err(Error::Invalid(
            "Say which keys, like: apex-analog protect WASD on --deeper 1.5, or all for every key".to_owned(),
        ));
    }
    let mut kb = ctx.keyboard()?;
    if let Some(ms) = wanted.ms {
        kb.set_protection_ms(ms)?;
        ctx.settle();
        let got = kb.protection_ms()?;
        if got != ms {
            return Err(Error::Apex(format!("Sent {ms} ms, but it reads back as {got} ms.")));
        }
        ctx.say(&format!("Protection lasts up to {ms} ms, and read it back."));
    }
    if let Some(keys) = wanted.keys {
        let names = fitted(&kb, keys)?;
        if let Some(mm) = wanted.deeper_mm {
            kb.set_protection_depth(&list(&names), mm)?;
        }
        if let Some(state) = wanted.state {
            kb.set_protection(&list(&names), state == OnOff::On)?;
        }
        ctx.settle();
        let wrong: Vec<&str> = kb
            .protection(&list(&names))?
            .into_iter()
            .filter(|(_, got)| {
                wanted.state.is_some_and(|s| got.on != (s == OnOff::On))
                    || wanted.deeper_mm.is_some_and(|mm| (got.deeper_mm - py_round(mm, 1)).abs() > 0.01)
            })
            .map(|(name, _)| name)
            .collect();
        read_back_wrong(&wrong)?;
        let done = match wanted.state {
            Some(OnOff::On) => "Protection on",
            Some(OnOff::Off) => "Protection off",
            None => "Protection's depth set",
        };
        ctx.say(&format!("{done} for {}, and read it back.", keys_count(names.len())));
    }
    let (settings, ms) = (kb.protection(&Keys::All)?, kb.protection_ms()?);
    ctx.say(&if json { as_json(&settings, ms).dumps() } else { in_words(&settings, ms) });
    Ok(0)
}

fn as_json(settings: &PerKey<Protection>, ms: u32) -> Json {
    let keys = settings
        .iter()
        .map(|(name, p)| (*name, Json::obj([("on", Json::Bool(p.on)), ("deeper", Json::Float(p.deeper_mm))])));
    Json::obj([("ms", Json::Int(ms.into())), ("keys", Json::obj(keys))])
}

fn in_words(settings: &PerKey<Protection>, ms: u32) -> String {
    let mut by_depth: Vec<(f64, Vec<&str>)> = Vec::new();
    for (name, protection) in settings.iter().filter(|(_, p)| p.on) {
        match by_depth.iter_mut().find(|(mm, _)| mm.to_bits() == protection.deeper_mm.to_bits()) {
            Some((_, names)) => names.push(name),
            None => by_depth.push((protection.deeper_mm, vec![name])),
        }
    }
    if by_depth.is_empty() {
        return "Protection on: no keys".to_owned();
    }
    by_depth.sort_by(|a, b| a.0.total_cmp(&b.0));
    let shown: Vec<String> =
        by_depth.iter().map(|(mm, names)| format!("{} {} mm deeper", names.join(" "), float_repr(*mm))).collect();
    format!("Protection on: {}, for up to {ms} ms after a neighbouring key fires", shown.join("; "))
}
