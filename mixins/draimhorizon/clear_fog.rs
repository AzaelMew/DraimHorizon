#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClearFog {
    Lava,
    Water,
    Nether,
}
impl ClearFog {
    pub const ALL: [Self; 3] = [Self::Lava, Self::Water, Self::Nether];
    pub fn key(self) -> &'static str {
        match self {
            Self::Lava => "clear_lava",
            Self::Water => "clear_water",
            Self::Nether => "clear_nether",
        }
    }
    pub fn read(saved: Option<&str>) -> bool {
        saved != Some("false")
    }
}
pub fn thinned(in_water: bool, dimension: &str, impaired: bool) -> Option<ClearFog> {
    if impaired {
        None
    } else if in_water {
        Some(ClearFog::Water)
    } else {
        (dimension == "minecraft:the_nether").then_some(ClearFog::Nether)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const NETHER: &str = "minecraft:the_nether";
    #[test]
    fn each_fog_is_cleared_unless_it_was_switched_off() {
        assert!(ClearFog::read(None) && ClearFog::read(Some("true")));
        assert!(!ClearFog::read(Some("false")));
        assert_eq!(
            ClearFog::ALL.map(ClearFog::key),
            ["clear_lava", "clear_water", "clear_nether"]
        );
    }
    #[test]
    fn water_comes_before_the_nether_and_other_worlds_keep_their_fog() {
        let overworld = "minecraft:overworld";
        assert_eq!(thinned(true, overworld, false), Some(ClearFog::Water));
        assert_eq!(thinned(true, NETHER, false), Some(ClearFog::Water));
        assert_eq!(thinned(false, NETHER, false), Some(ClearFog::Nether));
        assert_eq!(thinned(false, overworld, false), None);
    }
    #[test]
    fn blindness_and_darkness_keep_their_fog() {
        for in_water in [false, true] {
            assert_eq!(thinned(in_water, NETHER, true), None);
        }
    }
}
