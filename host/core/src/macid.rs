// Copied from Anathema d30b2971d, crates/anathema-xboot/src/macid.rs (BSD-3-Clause or MIT, see THIRD_PARTY.md): the
// generator and the file's format are its own, so that Anthem writes what Anathema's installer writes. Changed here:
// std instead of alloc, Anthem's crc32, `serial_date` and `mlb_ok` visible to identity.rs.
//! The optional generated hardware identity (`\anathema\xmacid`): a serial number, a logic board serial (MLB), a ROM
//! value and the model they belong to. Off unless the graphical installer was asked for it, behind a warning the user
//! confirmed (tools/m27/gui/README.md); without the file the system keeps its honest values (no serial, model
//! Anathema1,1, no MLB or ROM).
//!
//! The values are made once per installation and kept on the ESP, so they stay the same on every start. They are
//! never read from a real machine: the parts that may vary are random, within what OpenCorePkg's macserial would make
//! for the model (BSD-3-Clause: field layout and encoding in Utilities/macserial, the MLB blocks, and the AppleModels
//! data for the model, board-id and product codes). The ROM value starts with an Apple address prefix, as GenSMBIOS
//! (MIT) does it. See THIRD_PARTY.md. A collision with a real device (serial, MLB or network address) cannot be ruled
//! out. Nothing here checks a value against any server.
//!
//! The loader hands them to macOS as an Intel Mac's firmware does: `serial-number`, `model` and `board-id` on the
//! device tree root (the IOPlatformExpertDevice; AnathemaACPIPlatform turns `serial-number` into
//! IOPlatformSerialNumber), and MLB and ROM in /chosen, which AnathemaACPIPlatform stores as the NVRAM variables
//! 4D1EDE05-38C7-4A6A-9CC6-4BCCA8B38C14:MLB and :ROM (the names are longer than a device tree property name).

use crate::vdisk::crc32;
/// Starts the file's last line, the checksum.
const CHECK: &str = "check=";

/// Apple's base 34: digits and capitals without I and O.
const BASE34: &[u8; 34] = b"0123456789ABCDEFGHJKLMNPQRSTUVWXYZ";
/// Serial year characters, two per year (first and second half), for years ending in 0..9.
const YEAR_PAIRS: [&[u8; 2]; 10] = [b"CD", b"FG", b"HJ", b"KL", b"MN", b"PQ", b"RS", b"TV", b"WX", b"YZ"];
/// Serial week characters for weeks 1..26 of a half year.
const WEEKS: &[u8; 26] = b"123456789CDFGHJKLMNPQRTVWX";

/// Production lines a serial's places 6 to 8 can stand for (macserial's SERIAL_LINE_MIN..=MAX), and the largest one
/// whose first copy starts with "0" (SERIAL_LINE_REPR_MAX).
const LINES: u32 = 3400;
const LINE_REPR_MAX: u32 = 1155;

/// The blocks of an MLB around its board code (macserial's MLBBlock1..3; the repeats weigh them). Its "OP" is left
/// out: O is not in the checksum's alphabet.
const MLB_BLOCK1: &[&str] = &[
    "200", "600", "403", "404", "405", "303", "108", "207", "609", "501", "306", "102", "701", "301", "501", "101", "300",
    "130", "100", "270", "310", "902", "104", "401", "902", "500", "700", "802",
];
const MLB_BLOCK2: &[&str] = &["GU", "4N", "J9", "QX", "CD", "GU"];
const MLB_BLOCK3: &[&str] = &["1H", "1M", "AD", "1F", "A8", "UE", "JA", "JC", "8C", "CB", "FB"];

/// A few of Apple's address prefixes, from GenSMBIOS's Scripts/prefix.json (MIT, Copyright (c) 2018 CorpNewt).
const ROM_PREFIXES: &[[u8; 3]] = &[
    [0x00, 0x17, 0xf2],
    [0x00, 0x1c, 0xb3],
    [0x3c, 0x07, 0x54],
    [0xa4, 0x5e, 0x60],
    [0xac, 0xbc, 0x32],
    [0xf0, 0xb4, 0x79],
    [0xf4, 0x5c, 0x89],
];

/// One model the generator can make an identity for.
pub struct Model {
    pub id: &'static str,
    pub board_id: &'static str,
    /// the manufacturing location a new serial and MLB get (the one of macserial's example serial for the model)
    place: &'static str,
    /// the locations a file may name: identities made earlier picked among these
    locations: &'static [&'static str],
    /// the serial's last four characters (product code)
    products: &'static [&'static str],
    /// the MLB's board code (EEEE)
    boards: &'static [&'static str],
    years: (u32, u32),
    /// the first week of the first year (the model's release)
    first_week: u32,
}

/// The 2020 27-inch iMac: the last Intel iMac, a desktop like the PCs this runs on.
pub const IMAC20_1: Model = Model {
    id: "iMac20,1",
    board_id: "Mac-CFF7D910A743CAAF",
    place: "C02",
    locations: &["C02", "C07", "D25"],
    products: &["PN5T", "PN5Y", "PN5X", "PN5W", "PN5V", "PN78", "PN7D", "PN77", "PN7C"],
    boards: &["PHC1", "PHCD"],
    years: (2020, 2022),
    first_week: 31,
};

pub const MODELS: &[&Model] = &[&IMAC20_1];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MacId {
    pub model: &'static Model,
    pub serial: String,
    pub mlb: String,
    pub rom: [u8; 6],
}

impl core::fmt::Debug for Model {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.id)
    }
}
impl PartialEq for Model {
    fn eq(&self, o: &Self) -> bool {
        self.id == o.id
    }
}
impl Eq for Model {}

fn pick<'a, T>(next: &mut dyn FnMut() -> u64, from: &'a [T]) -> &'a T {
    &from[(next() % from.len() as u64) as usize]
}

fn b34(c: u8) -> Option<usize> {
    BASE34.iter().position(|&b| b == c)
}

/// The 17-character MLB checksum (FORMAT.md): odd places count three times, even ones once, the sum of the base 34
/// values is a multiple of 34.
fn mlb_sum(mlb: &[u8]) -> Option<usize> {
    let mut sum = 0;
    for (i, &c) in mlb.iter().enumerate() {
        sum += if i & 1 == mlb.len() & 1 { 3 } else { 1 } * b34(c)?;
    }
    Some(sum)
}

/// Makes a new identity for `model` from a random source (the installer passes the OS's random numbers).
pub fn generate(model: &'static Model, next: &mut dyn FnMut() -> u64) -> MacId {
    let years = model.years.1 - model.years.0 + 1;
    let year = model.years.0 + (next() % years as u64) as u32;
    let first = if year == model.years.0 { model.first_week } else { 1 };
    let week = first + (next() % (53 - first) as u64) as u32; // 1..=52
    let half = (week > 26) as usize;

    let mut serial = String::new();
    serial.push_str(model.place);
    serial.push(YEAR_PAIRS[(year % 10) as usize][half] as char);
    serial.push(WEEKS[(week - 1 - 26 * half as u32) as usize] as char);
    // the first copy of a production line, as macserial encodes it: the smallest first character that can hold the line
    let line = (next() % LINES as u64) as u32;
    let rmin = if line > LINE_REPR_MAX { (line - LINE_REPR_MAX).div_ceil(68) } else { 0 };
    for v in [rmin, (line - rmin * 68) / 34, (line - rmin * 68) % 34] {
        serial.push(BASE34[v as usize] as char);
    }
    serial.push_str(pick::<&str>(next, model.products));

    // the board is made the week before the Mac; before week 1 comes week 53 of the year before, as in macserial
    let (mlb_year, mlb_week) = if week == 1 { (year - 1, 53) } else { (year, week - 1) };
    // other blocks until the checksum is right (about one try in 34)
    let mlb = loop {
        let (a, b) = (pick(next, MLB_BLOCK1), pick(next, MLB_BLOCK2));
        let (board, c) = (pick(next, model.boards), pick(next, MLB_BLOCK3));
        let mlb = format!("{}{}{:02}{a}{b}{board}{c}", model.place, mlb_year % 10, mlb_week);
        if mlb_sum(mlb.as_bytes()).is_some_and(|s| s % 34 == 0) {
            break mlb;
        }
    };

    let mut rom = [0u8; 6];
    let r = next().to_le_bytes();
    rom.copy_from_slice(&r[..6]);
    // a Mac's ROM value is its first network port's address: one of Apple's prefixes, which are all unicast
    rom[..3].copy_from_slice(pick::<[u8; 3]>(next, ROM_PREFIXES));
    MacId { model, serial, mlb, rom }
}

/// Year and week a serial says, if it is a well formed 12-character serial of `model`.
pub(crate) fn serial_date(model: &Model, s: &[u8]) -> Option<(u32, u32)> {
    if s.len() != 12 || !model.locations.iter().any(|l| l.as_bytes() == &s[..3]) {
        return None;
    }
    if !model.products.iter().any(|p| p.as_bytes() == &s[8..]) || s[5..8].iter().any(|&c| b34(c).is_none()) {
        return None;
    }
    let (digit, half) = YEAR_PAIRS.iter().enumerate().find_map(|(d, p)| p.iter().position(|&c| c == s[3]).map(|h| (d as u32, h as u32)))?;
    let year = (model.years.0..=model.years.1).find(|y| y % 10 == digit)?;
    let week = WEEKS.iter().position(|&c| c == s[4])? as u32 + 1 + 26 * half;
    let first = if year == model.years.0 { model.first_week } else { 1 };
    (week >= first).then_some((year, week))
}

pub(crate) fn mlb_ok(model: &Model, m: &[u8]) -> bool {
    m.len() == 17
        && model.locations.iter().any(|l| l.as_bytes() == &m[..3])
        && m[3..9].iter().all(u8::is_ascii_digit)
        && model.boards.iter().any(|b| b.as_bytes() == &m[11..15])
        && mlb_sum(m).is_some_and(|s| s % 34 == 0)
}

impl MacId {
    /// Whether every value has a form `generate` gives or gave it (identities of earlier installers stay).
    pub fn valid(&self) -> bool {
        serial_date(self.model, self.serial.as_bytes()).is_some() && mlb_ok(self.model, self.mlb.as_bytes()) && self.rom[0] & 1 == 0
    }

    /// The file's text. The last line is a checksum of everything before it: most wrong characters in a serial or ROM
    /// value still look well formed, and a value that changed by itself must not count.
    pub fn render(&self) -> String {
        let rom: String = self.rom.iter().map(|b| format!("{b:02x}")).collect();
        let mut text = format!(
            "# A generated hardware identity, for software testing only (made by the installer once; see\n\
             # tools/m27/gui/README.md). Delete this file to go back to the system's own values.\n\
             model={}\nboard-id={}\nserial={}\nmlb={}\nrom={rom}\n",
            self.model.id, self.model.board_id, self.serial, self.mlb
        );
        let sum = crc32(text.as_bytes());
        text.push_str(&format!("{CHECK}{sum:08x}\n"));
        text
    }

    /// Reads the file. None unless its checksum is right and every field is there, belongs to a known model and is well
    /// formed: a damaged, cut or hand-edited file means no identity at all, not half of one.
    pub fn parse(text: &str) -> Option<MacId> {
        let (body, sum) = text.split_at(text.rfind(CHECK)?);
        if sum != format!("{CHECK}{:08x}\n", crc32(body.as_bytes())) {
            return None;
        }
        let text = body;
        let field = |k: &str| {
            text.lines().map(str::trim).find_map(|l| l.strip_prefix(k).and_then(|r| r.strip_prefix('='))).map(str::trim)
        };
        let model = *MODELS.iter().find(|m| Some(m.id) == field("model"))?;
        if field("board-id")? != model.board_id {
            return None;
        }
        let hex = field("rom")?;
        if hex.len() != 12 || !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let mut rom = [0u8; 6];
        for (i, b) in rom.iter_mut().enumerate() {
            *b = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
        }
        let id = MacId { model, serial: field("serial")?.into(), mlb: field("mlb")?.into(), rom };
        id.valid().then_some(id)
    }
}
