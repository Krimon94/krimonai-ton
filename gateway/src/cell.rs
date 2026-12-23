//! Building, reading and packing TON cells: what the gateway sends to the chain
//! and reads back. Cells from strangers (login) go through `ton::parse_boc` too.

use std::{collections::HashMap, sync::Arc};

use base64::{Engine, prelude::BASE64_STANDARD};
use sha2::{Digest, Sha256};

use crate::ton::{self, Address};

/// A finished cell. Cloning is cheap.
#[derive(Clone)]
pub struct Cell(Arc<Inner>);

struct Inner {
    /// Data with the end mark when the bits do not fill the last byte.
    data: Vec<u8>,
    bits: usize,
    refs: Vec<Cell>,
    hash: [u8; 32],
    depth: u16,
    /// 8 for a cell that only names a library, else 0.
    special: u8,
}

impl PartialEq for Cell {
    fn eq(&self, other: &Self) -> bool {
        self.0.hash == other.0.hash
    }
}

impl std::fmt::Debug for Cell {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Cell({})", hex::encode(self.0.hash))
    }
}

impl Inner {
    fn descriptors(&self) -> [u8; 2] {
        [
            self.refs.len() as u8 | self.special,
            (self.bits / 8 + self.bits.div_ceil(8)) as u8,
        ]
    }
}

impl Cell {
    fn new(data: Vec<u8>, bits: usize, refs: Vec<Cell>, special: u8) -> Self {
        let depth = refs.iter().map(|r| r.0.depth + 1).max().unwrap_or(0);
        let mut cell = Inner {
            data,
            bits,
            refs,
            hash: [0; 32],
            depth,
            special,
        };
        let mut h = Sha256::new();
        h.update(cell.descriptors());
        h.update(&cell.data);
        for r in &cell.refs {
            h.update(r.0.depth.to_be_bytes());
        }
        for r in &cell.refs {
            h.update(r.0.hash);
        }
        cell.hash = h.finalize().into();
        Self(Arc::new(cell))
    }

    /// Stands for code that the network keeps in its library under this hash.
    pub fn library(hash: &[u8; 32]) -> Self {
        Self::new([&[2][..], hash].concat(), 264, vec![], 8)
    }

    pub fn hash(&self) -> [u8; 32] {
        self.0.hash
    }

    pub fn read(&self) -> Slice<'_> {
        Slice {
            cell: self,
            bit: 0,
            next: 0,
        }
    }

    /// One root, ordinary cells only.
    pub fn from_boc(base64: &str) -> Option<Self> {
        let (flat, root) = ton::parse_boc(base64)?;
        // A child always comes after its parent.
        let mut made: HashMap<usize, Cell> = HashMap::new();
        for (i, c) in flat.iter().enumerate().rev() {
            let refs = c.refs.iter().map(|r| made[r].clone()).collect();
            made.insert(i, Self::new(c.data.clone(), c.bits, refs, 0));
        }
        made.remove(&root)
    }

    pub fn to_boc(&self) -> String {
        // Parents before children: a cell is written after everything below it, then all is reversed.
        fn walk(cell: &Cell, seen: &mut HashMap<[u8; 32], usize>, order: &mut Vec<Cell>) {
            if seen.contains_key(&cell.0.hash) {
                return;
            }
            cell.0.refs.iter().for_each(|r| walk(r, seen, order));
            seen.insert(cell.0.hash, order.len());
            order.push(cell.clone());
        }
        let (mut place, mut order) = (HashMap::new(), vec![]);
        walk(self, &mut place, &mut order);
        let count = order.len();
        assert!(count < 256, "our messages are small");
        let mut cells = vec![];
        for cell in order.iter().rev() {
            cells.extend(cell.0.descriptors());
            cells.extend(&cell.0.data);
            cells.extend(
                cell.0
                    .refs
                    .iter()
                    .map(|r| (count - 1 - place[&r.0.hash]) as u8),
            );
        }
        // With a checksum, one byte per reference, three per size.
        let mut out = vec![0xb5, 0xee, 0x9c, 0x72, 0x41, 3, count as u8, 1, 0];
        out.extend(&(cells.len() as u32).to_be_bytes()[1..]);
        out.push(0);
        out.extend(cells);
        out.extend(crc32c(&out).to_le_bytes());
        BASE64_STANDARD.encode(out)
    }
}

fn crc32c(data: &[u8]) -> u32 {
    !data.iter().fold(!0u32, |crc, b| {
        (0..8).fold(crc ^ *b as u32, |c, _| {
            if c & 1 == 1 {
                c >> 1 ^ 0x82f6_3b78
            } else {
                c >> 1
            }
        })
    })
}

/// Overflowing a cell is a mistake in our code, never in the input, so it panics.
#[derive(Default)]
pub struct Builder {
    data: Vec<u8>,
    bits: usize,
    refs: Vec<Cell>,
}

impl Builder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn bit(mut self, on: bool) -> Self {
        if self.bits.is_multiple_of(8) {
            self.data.push(0);
        }
        self.data[self.bits / 8] |= (on as u8) << (7 - self.bits % 8);
        self.bits += 1;
        self
    }

    pub fn uint(mut self, value: u128, bits: usize) -> Self {
        assert!(bits == 128 || value >> bits == 0, "the number does not fit");
        for i in (0..bits).rev() {
            self = self.bit(value >> i & 1 == 1);
        }
        self
    }

    pub fn bytes(self, bytes: &[u8]) -> Self {
        bytes.iter().fold(self, |b, x| b.uint(*x as u128, 8))
    }

    /// An amount of money: its length in bytes, then the number.
    pub fn coins(self, amount: u64) -> Self {
        let len = (64 - amount.leading_zeros() as usize).div_ceil(8);
        self.uint(len as u128, 4).uint(amount as u128, len * 8)
    }

    pub fn address(self, a: &Address) -> Self {
        self.uint(0b100, 3)
            .uint(a.workchain as u8 as u128, 8)
            .bytes(&a.hash)
    }

    pub fn maybe_address(self, a: Option<&Address>) -> Self {
        match a {
            Some(a) => self.address(a),
            None => self.uint(0, 2),
        }
    }

    pub fn reference(mut self, cell: Cell) -> Self {
        self.refs.push(cell);
        self
    }

    pub fn maybe_reference(self, cell: Option<Cell>) -> Self {
        match cell {
            Some(c) => self.bit(true).reference(c),
            None => self.bit(false),
        }
    }

    pub fn end(mut self) -> Cell {
        assert!(
            self.bits <= 1023 && self.refs.len() <= 4,
            "the cell is too big"
        );
        let bits = self.bits;
        if !bits.is_multiple_of(8) {
            self = self.bit(true);
        }
        Cell::new(self.data, bits, self.refs, 0)
    }
}

/// Reads a cell from its start. `None` when something else was there.
pub struct Slice<'a> {
    cell: &'a Cell,
    bit: usize,
    next: usize,
}

impl<'a> Slice<'a> {
    pub fn bit(&mut self) -> Option<bool> {
        let i = self.bit;
        self.bit += 1;
        (i < self.cell.0.bits).then(|| self.cell.0.data[i / 8] >> (7 - i % 8) & 1 == 1)
    }

    pub fn uint(&mut self, bits: usize) -> Option<u64> {
        assert!(bits <= 64);
        (0..bits).try_fold(0, |n, _| Some(n << 1 | self.bit()? as u64))
    }

    pub fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        let mut out = [0; N];
        for b in &mut out {
            *b = self.uint(8)? as u8;
        }
        Some(out)
    }

    /// Amounts above 64 bits do not exist in our channels.
    pub fn coins(&mut self) -> Option<u64> {
        let len = self.uint(4)? as usize;
        if len > 8 { None } else { self.uint(len * 8) }
    }

    pub fn maybe_address(&mut self) -> Option<Option<Address>> {
        match self.uint(2)? {
            0 => Some(None),
            2 if !self.bit()? => Some(Some(Address {
                workchain: self.uint(8)? as u8 as i8 as i32,
                hash: self.bytes()?,
            })),
            _ => None,
        }
    }

    pub fn address(&mut self) -> Option<Address> {
        self.maybe_address()?
    }

    pub fn reference(&mut self) -> Option<&'a Cell> {
        self.next += 1;
        self.cell.0.refs.get(self.next - 1)
    }

    /// Nothing is left.
    pub fn end(&self) -> Option<()> {
        (self.bit == self.cell.0.bits && self.next == self.cell.0.refs.len()).then_some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_is_read_back() {
        let a = Address {
            workchain: -1,
            hash: [0xA5; 32],
        };
        let shared = Builder::new().uint(5, 3).end();
        let cell = Builder::new()
            .coins(0)
            .coins(u64::MAX)
            .address(&a)
            .maybe_address(None)
            .reference(shared.clone())
            .maybe_reference(Some(Builder::new().reference(shared).end()))
            .maybe_reference(None)
            .end();
        let back = Cell::from_boc(&cell.to_boc()).unwrap();
        assert_eq!(back, cell);
        let mut s = back.read();
        assert_eq!((s.coins(), s.coins()), (Some(0), Some(u64::MAX)));
        assert_eq!((s.address(), s.maybe_address()), (Some(a), Some(None)));
        assert_eq!((s.bit(), s.bit(), s.end()), (Some(true), Some(false), None));
        assert_eq!(s.reference().unwrap().read().uint(3), Some(5));
        assert!(s.reference().is_some() && s.reference().is_none());
        assert_eq!((s.bit(), s.uint(1)), (None, None));
    }

    #[test]
    fn checksum_is_crc32c() {
        assert_eq!(crc32c(b"123456789"), 0xe306_9283);
    }
}
