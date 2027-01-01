//! All functions of a program, and the search in them. A large one has close to a million, so they are one long text.

use std::ops::Range;

/// A function of so many bytes or fewer hardly does more than jump to another one. Some programs are full of them.
pub const TINY: u32 = 16;

struct Item {
    ea: u64,
    size: u32,
    /// Where its name is in the text.
    at: u32,
    long: u32,
}

/// Sorted by address.
#[derive(Default)]
pub struct Names {
    text: String,
    /// The same in small letters, for the search. Every name is at the same place in it.
    low: String,
    items: Vec<Item>,
}

/// Which functions are looked for.
#[derive(Clone, Default, PartialEq)]
pub struct Wanted {
    pub words: String,
    /// Only in this part of the program.
    pub within: Option<Range<u64>>,
    pub tiny: bool,
}

/// The places in the list that match, and how many tiny ones do that were left out.
#[derive(Default)]
pub struct Matches {
    pub items: Vec<u32>,
    pub tiny: usize,
}

impl Names {
    /// Reads what `ida.py` wrote: address, size and name in each line.
    pub fn read(text: String) -> Self {
        let mut items = Vec::with_capacity(text.len() / 40);
        let mut at = 0;
        for line in text.split_inclusive('\n') {
            let mut parts = line.trim_end_matches(['\n', '\r']).splitn(3, '\t');
            if let (Some(ea), Some(size), Some(name)) = (parts.next(), parts.next(), parts.next())
                && let (Ok(ea), Ok(size)) = (u64::from_str_radix(ea, 16), u64::from_str_radix(size, 16))
            {
                let start = at + (name.as_ptr() as usize - line.as_ptr() as usize);
                items.push(Item { ea, size: size.min(u32::MAX.into()) as u32, at: start as u32, long: name.len() as u32 });
            }
            at += line.len();
        }
        items.sort_by_key(|i| i.ea);
        Self { low: text.to_ascii_lowercase(), text, items }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn ea(&self, i: usize) -> u64 {
        self.items.get(i).map_or(0, |i| i.ea)
    }

    pub fn size(&self, i: usize) -> u32 {
        self.items.get(i).map_or(0, |i| i.size)
    }

    pub fn name(&self, i: usize) -> &str {
        self.items.get(i).map_or("", |i| &self.text[i.at as usize..(i.at + i.long) as usize])
    }

    /// The function that this address is in. One can have parts elsewhere, which only IDA knows.
    pub fn around(&self, ea: u64) -> Option<usize> {
        let i = self.items.partition_point(|i| i.ea <= ea).checked_sub(1)?;
        (ea - self.items[i].ea < self.items[i].size.max(1).into()).then_some(i)
    }

    /// The function that begins here.
    pub fn at(&self, ea: u64) -> Option<usize> {
        self.items.binary_search_by_key(&ea, |i| i.ea).ok()
    }

    /// Where the function begins that has just this name, in small letters or not.
    pub fn called(&self, name: &str) -> Option<u64> {
        let name = name.to_ascii_lowercase();
        self.items.iter().find(|i| !name.is_empty() && self.low[i.at as usize..(i.at + i.long) as usize] == name).map(|i| i.ea)
    }

    /// Every word typed is in the name. The one that is called just so comes first, then those that begin with it.
    pub fn find(&self, wanted: &Wanted) -> Matches {
        let words = wanted.words.to_ascii_lowercase();
        let words: Vec<&str> = words.split_whitespace().collect();
        let (mut ranked, mut found) = ([const { vec![] }; 3], Matches::default());
        let items = match &wanted.within {
            Some(part) => self.items.partition_point(|i| i.ea < part.start)..self.items.partition_point(|i| i.ea < part.end),
            None => 0..self.items.len(),
        };
        for at in items {
            let item = &self.items[at];
            let name = &self.low[item.at as usize..(item.at + item.long) as usize];
            if !words.iter().all(|word| name.contains(word)) {
                continue;
            }
            if item.size <= TINY && !wanted.tiny {
                found.tiny += 1;
                continue;
            }
            let rank = match words.first() {
                Some(word) if name == *word => 0,
                Some(word) if name.starts_with(word) => 1,
                _ => 2,
            };
            ranked[rank].push(at as u32);
        }
        found.items = ranked.concat();
        found
    }
}

/// An address as people write it: `0x7FF6A0001230`, `7FF6A0001230`, `+0x1A2B30`, `demo.exe+1A2B30` or `sub_140001230`.
/// One below the image base is an offset from it.
pub fn place(text: &str, base: u64) -> Option<u64> {
    let text = text.trim();
    let (offset, digits) = match text.rsplit_once('+') {
        Some((_, digits)) => (true, digits.trim()),
        None => (false, text.strip_prefix("sub_").unwrap_or(text)),
    };
    let marked = digits.strip_prefix("0x").or(digits.strip_prefix("0X"));
    let bare = marked.unwrap_or(digits);
    // "add" and "dead" are words, too.
    let plain = marked.is_some() || offset || (bare.len() >= 5 && bare.contains(|c: char| c.is_ascii_digit()));
    let ea = u64::from_str_radix(bare, 16).ok().filter(|_| plain)?;
    if offset || ea < base { base.checked_add(ea) } else { Some(ea) }
}

/// A long name with its end, which tells more than its middle.
pub fn short(name: &str, most: usize) -> String {
    let all = name.chars().count();
    if all <= most || most < 8 {
        return name.into();
    }
    let front = most * 2 / 5;
    let back = most - front - 1;
    name.chars().take(front).chain(['…']).chain(name.chars().skip(all - back)).collect()
}

/// The first word of a name, by which uses are sorted: "update" of `update_reader_state`.
pub fn first_word(name: &str) -> &str {
    let name = name.trim_start_matches('_');
    name.split('_').next().unwrap_or(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some() -> Names {
        Names::read("1000\t40\tupdate_reader\n1040\t5\tjump_to_reader\n2000\t100\tget_Reader_state\n3000\t20\treader\n3020\t20\treader_tick\nbroken\n".into())
    }

    fn found(names: &Names, words: &str, within: Option<Range<u64>>, tiny: bool) -> (Vec<String>, usize) {
        let all = names.find(&Wanted { words: words.into(), within, tiny });
        (all.items.iter().map(|i| names.name(*i as usize).to_string()).collect(), all.tiny)
    }

    #[test]
    fn the_best_match_is_first_and_tiny_ones_are_counted() {
        let names = some();
        assert_eq!(names.len(), 5);
        assert_eq!(found(&names, "reader", None, false), (["reader", "reader_tick", "update_reader", "get_Reader_state"].map(String::from).to_vec(), 1));
        assert_eq!(found(&names, "reader to", None, true), (vec!["jump_to_reader".into()], 0));
        assert_eq!(found(&names, "READER state", None, false).0, ["get_Reader_state"]);
        assert_eq!(found(&names, "", Some(0x3000..0x4000), false).0, ["reader", "reader_tick"]);
        assert_eq!(found(&names, "nothing", None, false), (vec![], 0));
    }

    #[test]
    fn an_address_finds_its_function() {
        let names = some();
        assert_eq!([0xfff, 0x1000, 0x103f, 0x1044, 0x1045, 0x20ff].map(|ea| names.around(ea).map(|i| names.name(i).to_string())), [None, Some("update_reader".into()), Some("update_reader".into()), Some("jump_to_reader".into()), None, Some("get_Reader_state".into())]);
        assert_eq!((names.at(0x2000), names.at(0x2001)), (Some(2), None));
    }

    #[test]
    fn addresses_are_read_as_people_write_them() {
        let base = 0x1_4000_0000;
        let read = |text| place(text, base);
        for text in ["0x140001230", "140001230", "sub_140001230", "+0x1230", "demo.exe+1230", "demo.exe + 0x1230", "0x1230", " 01230 "] {
            assert_eq!(read(text), Some(0x1_4000_1230), "{text}");
        }
        for text in ["add", "decade", "dead", "1230", "update_reader", "", "+", "0x", "0xZZ", "a+b c"] {
            assert_eq!(read(text), None, "{text}");
        }
        assert_eq!(place("+FFFFFFFFFFFFFFFF", base), None);
    }

    #[test]
    fn a_long_name_keeps_its_end() {
        assert_eq!(short("read_every_column_title_from_sheet1", 20), "read_eve…from_sheet1");
        assert_eq!(short("short", 20), "short");
        assert_eq!(short("ünïcödé_nämé_thät_is_löng", 12).chars().count(), 12);
        assert_eq!([first_word("update_it"), first_word("__tick"), first_word("main"), first_word("")], ["update", "tick", "main", ""]);
    }
}
