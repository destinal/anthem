//! The start of a disk with a partition table, for the tests of vdisk.rs and of machines on such a disk.

pub const APFS_AT: usize = 1024 + 128;
const APFS: [u8; 16] = [0xef, 0x57, 0x34, 0x7c, 0x00, 0x00, 0xaa, 0x11, 0xaa, 0x11, 0x00, 0x30, 0x65, 0x43, 0xec, 0xac];

/// (written another way than vdisk.rs has it)
fn crc32(data: &[u8]) -> u32 {
    let mut c = u32::MAX;
    for b in data {
        for i in 0..8 {
            let bit = (c ^ u32::from(b >> i)) & 1;
            c >>= 1;
            if bit == 1 {
                c ^= 0xedb8_8320;
            }
        }
    }
    !c
}

/// A disk's first 34 sectors: an EFI partition and APFS up to the end of a disk of `bytes`.
pub fn head(bytes: u64) -> Vec<u8> {
    let last = bytes / 512 - 1;
    let mut d = vec![0u8; 34 * 512];
    d[450] = 0xee;
    d[458..462].copy_from_slice(&(last as u32).to_le_bytes());
    d[510..512].copy_from_slice(&[0x55, 0xaa]);
    d[1024..1040].fill(0x11); // (some other kind)
    d[1056..1064].copy_from_slice(&2048u64.to_le_bytes());
    d[1064..1072].copy_from_slice(&4095u64.to_le_bytes());
    d[APFS_AT..APFS_AT + 16].copy_from_slice(&APFS);
    d[APFS_AT + 32..APFS_AT + 40].copy_from_slice(&4096u64.to_le_bytes());
    d[APFS_AT + 40..APFS_AT + 48].copy_from_slice(&(last - 40).to_le_bytes());
    d[512..520].copy_from_slice(b"EFI PART");
    d[520..524].copy_from_slice(&[0, 0, 1, 0]);
    d[524..528].copy_from_slice(&92u32.to_le_bytes());
    d[536..544].copy_from_slice(&1u64.to_le_bytes());
    d[544..552].copy_from_slice(&last.to_le_bytes());
    d[552..560].copy_from_slice(&34u64.to_le_bytes());
    d[560..568].copy_from_slice(&(last - 33).to_le_bytes());
    d[568..584].fill(7);
    d[584..592].copy_from_slice(&2u64.to_le_bytes());
    d[592..596].copy_from_slice(&128u32.to_le_bytes());
    d[596..600].copy_from_slice(&128u32.to_le_bytes());
    seal(&mut d);
    d
}

pub fn seal(d: &mut [u8]) {
    let c = crc32(&d[1024..]);
    d[600..604].copy_from_slice(&c.to_le_bytes());
    d[528..532].fill(0);
    let c = crc32(&d[512..604]);
    d[528..532].copy_from_slice(&c.to_le_bytes());
}
