//! Load appearances.dat (protobuf) and extract item flags needed for wire parsing and walkability.

use std::collections::HashMap;
use std::path::Path;

pub mod proto {
    pub mod appearances {
        include!(concat!(env!("OUT_DIR"), "/tibia.protobuf.appearances.rs"));
    }
    #[allow(dead_code)]
    pub mod shared {
        include!(concat!(env!("OUT_DIR"), "/tibia.protobuf.shared.rs"));
    }
}

/// Compact per-item info needed for wire parsing and walkability checks.
#[derive(Clone, Copy, Default)]
#[allow(dead_code)]
pub struct ItemInfo {
    // Walkability flags
    pub block_solid: bool,    // unpass → tile not walkable
    pub block_path: bool,     // avoid → pathfinding blocked
    pub is_floorchange: bool, // stairs/holes/ramps — causes floor change when stepped on

    // Wire format flags (determine how many bytes to skip when parsing)
    pub stackable: bool,   // +1 byte (count)
    pub fluid: bool,       // +1 byte (fluid type)
    pub container: bool,   // +1 byte (container type) + variable
    pub podium: bool,      // +variable bytes (outfit + mount + dir + vis)
    pub upgrade_class: u8, // +1 byte if > 0
    pub has_timer: bool,   // +5 bytes (u32 + u8)
    pub wear_out: bool,    // +5 bytes (u32 + u8)
    pub deco_kit: bool,    // +2 bytes (u16)
}

// Floorchange item IDs extracted from Crystal Server data/items/items.xml
// DOWN: holes, trapdoors, stairs leading down
const FLOORCHANGE_DOWN: &[u16] = &[
    166, 167, 293, 294, 369, 370, 385, 394, 411, 412, 413, 414, 428, 432, 433, 434, 437, 438, 469,
    476, 482, 483, 484, 485, 566, 567, 594, 595, 600, 601, 604, 605, 607, 609, 610, 615, 859, 868,
    874, 877, 1066, 1067, 1080, 1156, 4823, 4824, 4825, 4826, 5081, 5544, 5691, 5731, 5763, 6127,
    6128, 6129, 6130, 6172, 6173, 6754, 6755, 6756, 6917, 6918, 6919, 6920, 6921, 6922, 6923, 6924,
    7053, 7181, 7182, 7476, 7477, 7478, 7479, 7515, 7516, 7517, 7518, 7520, 7521, 7522, 7729, 7730,
    7731, 7732, 7733, 7734, 7735, 7736, 7737, 7755, 7767, 7768, 8144, 8658, 8690, 8709, 8932,
    12203, 12236, 12799, 12961, 14133, 14134, 14135, 15145, 15146, 16265, 16266, 16267, 16268,
    16269, 16270, 16271, 16272, 16696, 16697, 16698, 16699, 16700, 16701, 16702, 16703, 16785,
    16786, 16787, 16788, 16789, 16790, 16791, 16792, 17239, 18642, 18643, 18644, 18645, 18646,
    18647, 18648, 18649, 19143, 19220, 20259, 20260, 20261, 20262, 20263, 20328, 20329, 20330,
    20331, 20332, 20344, 20469, 20470, 20471, 20472, 20473, 20488, 20489, 21034, 21342, 21344,
    21971, 21972, 21973, 22157, 22748, 23364, 27628, 28655, 30452, 30453, 31168, 32020, 33709,
    34166, 34255, 35216, 35494, 38831, 38832, 39817, 43372, 49161, 49906, 50069, 50070, 50071,
    50072, 50082, 50083, 50084, 50085, 50121, 51366, 51677, 51678, 51679, 51680, 52547,
];
// UP: ramps, stairs (walking N/S/E/W on these changes floor up)
const FLOORCHANGE_UP: &[u16] = &[
    855, 856, 1947, 1950, 1952, 1954, 1956, 1958, 1960, 1962, 1964, 1966, 1969, 1971, 1973, 1975,
    1977, 1978, 2192, 2194, 2196, 2198, 5033, 5035, 5037, 5039, 5257, 5258, 5259, 6909, 6911, 6913,
    6915, 7542, 7544, 7546, 7548, 7881, 7887, 7888, 8657, 8830, 8831, 10206, 11365, 11707, 11709,
    13341, 13342, 13559, 13561, 13564, 13567, 13570, 13573, 13576, 13579, 13582, 13585, 13588,
    13591, 13716, 13718, 13720, 13722, 14932, 14934, 14936, 14938, 15108, 15110, 15112, 15114,
    15144, 16680, 16682, 16684, 16686, 16688, 16690, 16692, 16694, 17230, 17394, 17395, 18650,
    18652, 18654, 18656, 19590, 19591, 20124, 20224, 20225, 20253, 20254, 20255, 20256, 20333,
    20334, 20335, 20336, 20491, 20492, 20494, 20496, 20750, 20751, 20753, 20755, 21564, 21566,
    21568, 21570, 22156, 22517, 22565, 22566, 22749, 23858, 23860, 23862, 23864, 24806, 24808,
    24810, 24812, 25016, 25018, 25020, 25022, 27629, 28357, 28359, 28361, 28363, 29109, 29111,
    29113, 29115, 29137, 29139, 29141, 29143, 30757, 30759, 30761, 30763, 30820, 30822, 30824,
    30826, 30904, 30906, 30908, 30910, 30912, 30914, 30916, 30918, 31129, 31130, 31907, 33175,
    33177, 33179, 33181, 33204, 33206, 33208, 33210, 33233, 33235, 33237, 33239, 33256, 33258,
    33260, 33262, 34165, 36444, 36446, 36448, 36450, 37964, 37966, 37968, 37970, 39721, 39722,
    39919, 39921, 39923, 39925, 40262, 40263, 40279, 40281, 40296, 40298, 40302, 40428, 40430,
    40432, 40434, 42391, 42393, 42395, 42397, 42619, 42621, 42623, 42632, 42965, 42967, 42969,
    42971, 43130, 43132, 43134, 43160, 43162, 43164, 44271, 44273, 44275, 44277, 44560, 44896,
    44898, 44900, 44902, 44942, 44943, 44946, 44948, 45154, 45156, 45158, 45160, 45395, 45397,
    45399, 45401, 49657, 49659, 49661, 49663, 49776, 49777, 49778, 49779, 49780, 49781, 49782,
    49783, 49937, 49939, 49941, 49943, 50547, 50551, 50553, 50555, 51313, 51875, 51877, 51879,
    51881, 51896, 52172, 52174, 52176, 52237, 52239, 52241, 52243, 52245, 53431, 53433, 53437,
    53441, 53945, 53947, 53949, 53951, 54020, 54023, 54026, 54185, 54187, 54189, 54224, 54226,
    54228, 54578, 54581, 54584,
];

/// Database of all item appearances loaded from appearances.dat.
pub struct ItemDatabase {
    items: HashMap<u16, ItemInfo>,
}

impl ItemDatabase {
    /// Load item database from an appearances.dat protobuf file.
    pub fn load(path: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        use prost::Message;

        let data = std::fs::read(path)?;
        let appearances = proto::appearances::Appearances::decode(&data[..])?;

        let mut items = HashMap::with_capacity(appearances.object.len());

        for obj in &appearances.object {
            let id = match obj.id {
                Some(id) => id as u16,
                None => continue,
            };

            let flags = match &obj.flags {
                Some(f) => f,
                None => {
                    items.insert(id, ItemInfo::default());
                    continue;
                }
            };

            let upgrade_class = flags
                .upgradeclassification
                .as_ref()
                .and_then(|u| u.upgrade_classification)
                .unwrap_or(0) as u8;

            let is_fc = FLOORCHANGE_DOWN.binary_search(&id).is_ok()
                || FLOORCHANGE_UP.binary_search(&id).is_ok();

            let info = ItemInfo {
                block_solid: flags.unpass.unwrap_or(false),
                block_path: flags.avoid.unwrap_or(false),
                is_floorchange: is_fc,
                stackable: flags.cumulative.unwrap_or(false),
                fluid: flags.liquidcontainer.unwrap_or(false) || flags.liquidpool.unwrap_or(false),
                container: flags.container.unwrap_or(false),
                podium: flags.show_off_socket.unwrap_or(false),
                upgrade_class,
                has_timer: flags.expire.unwrap_or(false)
                    || flags.expirestop.unwrap_or(false)
                    || flags.clockexpire.unwrap_or(false),
                wear_out: flags.wearout.unwrap_or(false),
                deco_kit: flags.deco_item_kit.unwrap_or(false),
            };

            items.insert(id, info);
        }

        let unpass_count = items.values().filter(|i| i.block_solid).count();
        let block_path_count = items.values().filter(|i| i.block_path).count();
        let floorchange_count = items.values().filter(|i| i.is_floorchange).count();
        eprintln!(
            "[ItemDatabase] Loaded {} items from {} (unpass={}, avoid={}, floorchange={})",
            items.len(),
            path.display(),
            unpass_count,
            block_path_count,
            floorchange_count,
        );

        Ok(Self { items })
    }

    /// Build a database from explicit entries, without an appearances.dat.
    #[cfg(test)]
    pub fn from_items(items: impl IntoIterator<Item = (u16, ItemInfo)>) -> Self {
        Self {
            items: items.into_iter().collect(),
        }
    }

    /// Get item info by ID. Returns default (non-blocking, no extra bytes) for unknown items.
    #[inline]
    pub fn get(&self, id: u16) -> ItemInfo {
        self.items.get(&id).copied().unwrap_or_default()
    }

    /// Check if an item ID exists in the database.
    #[inline]
    pub fn contains(&self, id: u16) -> bool {
        self.items.contains_key(&id)
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floorchange_tables_are_sorted_for_binary_search() {
        assert!(FLOORCHANGE_DOWN.is_sorted_by(|a, b| a < b));
        assert!(FLOORCHANGE_UP.is_sorted_by(|a, b| a < b));
    }

    /// Run with `APPEARANCES_DAT=<crystalserver>/data/items/appearances.dat cargo test -- --ignored`.
    #[test]
    #[ignore = "needs an appearances.dat from Crystal Server"]
    fn loads_crystal_appearances() {
        let path = std::env::var("APPEARANCES_DAT").expect("APPEARANCES_DAT");
        let db = ItemDatabase::load(Path::new(&path)).unwrap();
        assert!(db.get(3155).stackable); // sudden death rune
        assert!(db.get(2854).container); // backpack
        assert!(FLOORCHANGE_DOWN
            .iter()
            .chain(FLOORCHANGE_UP)
            .all(|&id| db.contains(id)));
    }
}
