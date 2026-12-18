//! How loud Game and Chat play.

/// Game's and Chat's volumes in percent, as a ChatMix dial reports them: both 100 in the middle, and one falling as
/// the dial turns towards the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mix {
    pub game: u8,
    pub chat: u8,
}

impl Mix {
    /// From a balance set by hand: -100 is all Game, 0 both full, 100 all Chat.
    pub fn from_balance(balance: i8) -> Mix {
        let balance = i16::from(balance).clamp(-100, 100);
        let percent = |v: i16| u8::try_from(v).unwrap_or(100);
        Mix { game: percent(100 - balance.max(0)), chat: percent(100 + balance.min(0)) }
    }

    /// A percentage as a PipeWire volume, on the cubic scale desktop volume controls use, so 50% sounds half as loud
    /// rather than barely quieter.
    pub fn amplitude(percent: u8) -> f64 {
        (f64::from(percent.min(100)) / 100.0).powi(3)
    }
}

#[cfg(test)]
mod tests {
    use super::Mix;

    #[test]
    fn a_balance_turns_one_side_down() {
        assert_eq!(Mix::from_balance(0), Mix { game: 100, chat: 100 });
        assert_eq!(Mix::from_balance(-100), Mix { game: 100, chat: 0 });
        assert_eq!(Mix::from_balance(40), Mix { game: 60, chat: 100 });
        assert_eq!(Mix::from_balance(i8::MIN), Mix { game: 100, chat: 0 });
        assert!((Mix::amplitude(50) - 0.125).abs() < 1e-12);
        assert!((Mix::amplitude(200) - 1.0).abs() < 1e-12);
    }
}
