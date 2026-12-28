//! Whose terms hold for a thing: which text of its repository has them, and which license that text is.

use super::place::{above, below, last};
use crate::market::{Entry, License};
use std::ops::RangeInclusive;

/// How a file ends that is about licenses and holds no terms.
const CODE: [&str; 14] = [".PY", ".JS", ".MJS", ".CJS", ".TS", ".TSX", ".RS", ".GO", ".RB", ".SH", ".PS1", ".JSON", ".YML", ".YAML"];

/// A name, the words that a license begins and ends with, and how long it is from the one to the other as `words` has it.
type Known = (&'static str, &'static str, &'static str, RangeInclusive<usize>);

const MIT: &str = "permission is hereby granted free of charge to any person obtaining a copy";
const APACHE: &str = "apache license version 2 0 january 2004";
const ISC: &str = "permission to use copy modify and or distribute this software for any purpose with or without fee is hereby granted";
const BSD: &str = "redistribution and use in source and binary forms with or without modification are permitted";

/// What the license of Apache wants to stand in each file. Many write it above or below the license too, and it adds nothing.
const NOTE: &str = "licensed under the apache license version 2 0 the license you may not use this file except in compliance with the license you may obtain a copy of the license at http www apache org licenses license 2 0 unless required by applicable law or agreed to in writing software distributed under the license is distributed on an as is basis without warranties or conditions of any kind either express or implied see the license for the specific language governing permissions and limitations under the license";

/// The licenses that Luma knows by their words. The lengths are those of some hundred real texts, and leave room for
/// another spelling or a name, but not for a sentence more. The last four could not be measured.
const ALL: [Known; 19] = [
    ("MIT", MIT, "dealings in the software", 960..=1_020),
    ("MIT-0", MIT, "dealings in the software", 800..=840),
    // With what stands at its end about how to use it, and without.
    ("Apache-2.0", APACHE, "within third party archives", 9_360..=9_400),
    ("Apache-2.0", APACHE, "any such warranty or additional liability", 8_800..=8_880),
    ("ISC", ISC, "performance of this software", 655..=705),
    ("0BSD", ISC, "performance of this software", 580..=600),
    ("BSD-2-Clause", BSD, "possibility of such damage", 1_170..=1_210),
    ("BSD-3-Clause", BSD, "possibility of such damage", 1_320..=1_420),
    ("MPL-2.0", "mozilla public license version 2 0", "defined by the mozilla public license v 2 0", 14_300..=14_400),
    ("GPL-3.0", "gnu general public license version 3 29 june 2007", "why not lgpl html", 33_400..=33_600),
    ("GPL-2.0", "gnu general public license version 2 june 1991", "instead of this license", 17_100..=17_300),
    ("LGPL-3.0", "gnu lesser general public license version 3 29 june 2007", "to choose that version for the library", 7_100..=7_250),
    ("LGPL-2.1", "gnu lesser general public license version 2 1 february 1999", "that s all there is to it", 25_100..=25_400),
    ("CC0-1.0", "cc0 1 0 universal", "or use of the work", 6_600..=6_750),
    ("Unlicense", "this is free and unencumbered software released into the public domain", "unlicense org", 1_140..=1_200),
    ("AGPL-3.0", "gnu affero general public license version 3 19 november 2007", "gnu org licenses", 30_000..=36_000),
    ("CC-BY-4.0", "attribution 4 0 international", "creative commons may be contacted at creativecommons org", 10_000..=22_000),
    ("CC-BY-SA-4.0", "attribution sharealike 4 0 international", "creative commons may be contacted at creativecommons org", 10_000..=22_000),
    ("CC-BY-4.0", "creative commons attribution 4 0 international public license", "creative commons may be contacted at creativecommons org", 10_000..=22_000),
];

/// Words that take something back or want something. They stand in no title and beside no name.
const LIMITS: [&str; 54] = [
    "not", "only", "except", "excluding", "excludes", "unless", "must", "however", "provided", "additional", "additionally", "restriction", "restrictions", "restricted", "prohibited", "prohibits", "forbidden", "permitted", "allowed", "commercial", "commercially",
    "noncommercial", "proprietary", "confidential", "pay", "paid", "pays", "fee", "fees", "cost", "costs", "dollars", "month", "monthly", "yearly", "ask", "expire", "expires", "ends", "trial", "days", "need", "needs", "needed", "requires", "required",
    "purchase", "subscription", "companies", "permission", "consent", "written", "use", "used",
];

/// The words of which titles are made.
const TITLE: [&str; 51] = [
    "the", "mit", "isc", "bsd", "apache", "license", "licence", "version", "clause", "simplified", "new", "revised", "modified", "expat", "txt", "md", "end", "of", "terms", "and", "conditions", "copying", "unlicense", "gnu", "general", "public", "lesser",
    "affero", "mozilla", "mpl", "gpl", "lgpl", "agpl", "cc0", "universal", "creative", "commons", "attribution", "international", "sharealike", "spdx", "identifier", "zero", "legal", "code", "free", "software", "original", "x11", "cc", "by",
];

/// The text with the terms for a folder: the nearest one on the way up to the root, and a notice that lies beside it.
#[derive(Debug, Default, PartialEq)]
pub struct Terms {
    pub text: Option<Entry>,
    pub notice: Option<Entry>,
    /// The folder they lie in.
    pub at: String,
}

pub fn terms(entries: &[Entry], folder: &str) -> Terms {
    let named = |e: &Entry, starts: &[&str]| {
        let name = last(&e.path).to_ascii_uppercase();
        // LICENSE, LICENSE.txt, LICENSE.apache and LICENSE-MIT, but no license.py.
        !CODE.iter().any(|end| name.ends_with(end)) && starts.iter().any(|start| name.strip_prefix(start).is_some_and(|rest| rest.is_empty() || rest.starts_with(['.', '-', '_'])))
    };
    let find = |at: &str, starts: &[&str]| entries.iter().find(|e| below(&e.path, at).is_some_and(|rest| !rest.contains('/')) && named(e, starts)).cloned();
    for starts in [["LICENSE", "LICENCE", "COPYING"].as_slice(), &["NOTICE"]] {
        if let Some((at, text)) = std::iter::once(folder).chain(above(folder)).find_map(|at| Some((at, find(at, starts)?))) {
            return Terms { notice: find(at, &["NOTICE"]).filter(|notice| *notice != text), text: Some(text), at: at.into() };
        }
    }
    Terms::default()
}

/// What a text with terms is.
#[derive(Debug, PartialEq)]
enum Text {
    /// This license, whole, and nothing beside it but its title, who holds the rights, and an address.
    Named(&'static str),
    /// One that begins like a known one, and says something else besides.
    Changed,
    Strange,
}

/// A text without all that differs between two copies of a license: its lines, its signs, and the size of its letters.
pub fn words(text: &str) -> String {
    text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ")
}

fn known(own: &str) -> Text {
    let text = words(own).replace("https", "http");
    // It stands above a known license and takes back the right to sell.
    if text.contains("commons clause") {
        return Text::Changed;
    }
    let mut begins = false;
    for (name, first, last, long) in ALL {
        let Some(from) = text.find(first) else { continue };
        begins = true;
        let to = text.rfind(last).map_or(0, |at| at + last.len());
        if long.contains(&to.saturating_sub(from)) && plain(own, &text[..from], &text[to..]) {
            return Text::Named(name);
        }
    }
    if begins { Text::Changed } else { Text::Strange }
}

/// Whether what stands before and behind a license in this text is no more than its title and a few names. A longer text, or
/// one in letters that `LIMITS` has no words for, may say anything.
fn plain(text: &str, before: &str, after: &str) -> bool {
    fn fine<'a>(lines: impl Iterator<Item = &'a str>, part: &str, last: bool) -> bool {
        let mut left = part.split_whitespace().count();
        lines.map(|own| (own, words(own).replace("https", "http"))).all(|(own, line)| {
            let all: Vec<_> = line.split_whitespace().collect();
            let n = left.min(all.len());
            left -= n;
            // Of a line with a part of the license in it, only the rest is looked at, and that is no more than its title.
            beside(if last { &all[all.len() - n..] } else { &all[..n] }, if n == all.len() { own } else { "" })
        })
    }
    let short = |part: &str| part.replace(NOTE, "").len();
    let strange = before.chars().chain(after.chars()).filter(|c| !c.is_ascii()).count();
    short(before) + short(after) <= 400 && strange <= 40 && fine(text.split('\n'), before, false) && fine(text.split('\n').rev(), after, true)
}

/// Whether a line beside a license is a title, names with their years, an address, or the note of Apache. It is given by its
/// words, and as it stands there.
fn beside(line: &[&str], own: &str) -> bool {
    let number = |word: &str| word.parse::<u32>().is_ok();
    let title = |line: &[&str]| line.iter().all(|word| TITLE.contains(word) || word.len() < 3 && number(word));
    match line {
        _ if title(line) || NOTE.contains(&line.join(" ")) => true,
        ["this", "project" | "software" | "package" | "library" | "crate" | "repository" | "skill" | "plugin" | "work" | "code", "is", "licensed" | "released" | "distributed" | "available", "under", rest @ ..] => title(rest),
        _ => line.len() <= 24 && !line.iter().any(|word| LIMITS.contains(word)) && names(own),
    }
}

/// Whether these are only names, years and addresses, and no sentence. Whatever a sentence says of the rights would count
/// beside a license, and no list has all the words for it. But a sentence has small words, and names have few.
fn names(line: &str) -> bool {
    const SMALL: [&str; 39] = [
        "a", "al", "all", "and", "authors", "by", "c", "co", "contributors", "copyright", "da", "de", "den", "der", "developers", "di", "du", "et", "for", "from", "holder", "holders", "http", "https", "la", "maintainers", "name", "of", "other", "others", "owner", "present", "project", "reserved", "rights",
        "the", "van", "von", "yyyy",
    ];
    const SENTENCE: [&str; 45] = [
        "all", "any", "anyone", "are", "as", "be", "belong", "belongs", "earn", "earns", "everyone", "give", "gives", "half", "has", "have", "if", "in", "is", "it", "its", "made", "makes", "may", "more", "on", "own", "owns", "see", "sell", "share", "shares", "takes",
        "that", "these", "this", "when", "who", "whoever", "will", "with", "work", "you", "your", "conditions",
    ];
    let plain = |word: &str| word.trim_matches(|c: char| !c.is_alphanumeric()).to_string();
    let line = line.replace("All rights reserved", "").replace("all rights reserved", "").replace("All Rights Reserved", "");
    // Behind an address nobody has to write more, but its own words are not those of a sentence.
    let all: Vec<_> = line.split_whitespace().filter(|word| !word.contains(['@', '/'])).map(plain).filter(|word| !word.is_empty()).collect();
    let small = all.iter().filter(|word| word.starts_with(char::is_lowercase) && !SMALL.contains(&word.as_str())).count();
    let sentence = all.iter().filter(|word| SENTENCE.contains(&word.to_lowercase().as_str())).count();
    // The letters of China and Japan are neither small nor big, and a few of them are a sentence.
    let strange = all.iter().map(|word| word.chars().filter(|c| c.is_alphabetic() && !c.is_lowercase() && !c.is_uppercase()).count()).max();
    small <= 2 && sentence == 0 && strange.unwrap_or(0) <= 6
}

/// The names of licenses that a maker may write into the head of a text or on a card.
fn claimed(name: &str) -> Option<&'static str> {
    let name = name.trim().trim_matches(['"', '\'']).to_lowercase().replace(' ', "-");
    let name = name.trim_end_matches("-only").trim_end_matches("-or-later").trim_end_matches("-license");
    let name = if ["apache-license-2.0", "apache-2", "apache2.0", "apache-license,-version-2.0"].contains(&name) { "apache-2.0" } else { name };
    ALL.into_iter().map(|(known, ..)| known).find(|known| known.eq_ignore_ascii_case(name))
}

/// The license of a thing. `text` is where its terms stand in what was loaded, and the text itself if it could be loaded.
/// `hub` is GitHub's word on the repository, if it is about this very text, and `says` that of the maker.
pub fn license(text: Option<(&str, Option<&str>)>, hub: Option<&str>, says: Option<&str>) -> License {
    let hub = hub.filter(|name| !["", "NOASSERTION", "NONE"].contains(name));
    match text {
        // Nothing holds for it but what its maker says.
        None => says.and_then(claimed).map_or(License::Missing, |name| License::Named(format!("{name}, says its maker"))),
        Some((_, None)) => License::Unchecked,
        Some((path, Some(text))) => match (known(text), hub) {
            (Text::Named(name), _) | (Text::Strange, Some(name)) => License::Named(name.into()),
            _ => License::Own(path.into()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::market::wire::place::tests::list;

    const MIT_TEXT: &str = "Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the \"Software\"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:\n\nThe above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.\n\nTHE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.\n";

    /// As long as a real one, with its first and last words.
    fn long(name: &str) -> String {
        let (_, first, last, long) = ALL.into_iter().find(|(known, ..)| *known == name).unwrap();
        let room = long.start() + 5 - first.len() - last.len();
        format!("{first} {} {last}", "x".repeat(room))
    }

    #[test]
    fn the_nearest_terms_hold() {
        let all = list(&["LICENSE", "NOTICE", "license.py", "a/licence.md", "a/b/SKILL.md", "c/SKILL.md", "d/NOTICE.txt", "d/LICENSE-MIT", "e/deep/LICENSE"]);
        let of = |folder: &str| {
            let terms = terms(&all, folder);
            (terms.text.map(|e| e.path).unwrap_or_default(), terms.notice.map(|e| e.path).unwrap_or_default(), terms.at)
        };
        let three = |a: &str, b: &str, c: &str| (a.to_string(), b.to_string(), c.to_string());
        assert_eq!([of("a/b"), of("c"), of("d"), of("e"), of("")], [three("a/licence.md", "", "a"), three("LICENSE", "NOTICE", ""), three("d/LICENSE-MIT", "d/NOTICE.txt", "d"), three("LICENSE", "NOTICE", ""), three("LICENSE", "NOTICE", "")]);
        // A notice counts only where nothing else is.
        assert_eq!(terms(&list(&["NOTICE", "x/SKILL.md"]), "x").text.unwrap().path, "NOTICE");
        assert_eq!(terms(&list(&["license.py", "licenses.md", "x/SKILL.md"]), "x"), Terms::default());
        assert_eq!([".apache", "-2.0.txt", "_MIT", ".rst"].map(|end| terms(&list(&["LICENSE", &format!("x/License{end}")]), "x").at), ["x"; 4]);
    }

    #[test]
    fn a_license_is_known_by_all_of_its_words() {
        for (name, ..) in ALL {
            assert_eq!(known(&long(name)), Text::Named(name), "{name}");
        }
        assert_eq!(known(&format!("# The MIT License (MIT)\r\n\r\nCopyright (c) 2025 Zoë Müller, 山田太郎. All rights reserved.\r\n\r\n{}", MIT_TEXT.replace(' ', "\r\n "))), Text::Named("MIT"));
        for (above, below) in [("MIT License\n\nCopyright (c) 2015-present A and contributors\nCopyright (c) 2014 B <b@b.example>", ""), ("The MIT License (MIT)\n=====================\n\n(c) 2025 A, B GmbH\n2019, C", "https://opensource.org/licenses/MIT"), ("", "END OF TERMS AND CONDITIONS")] {
            assert_eq!(known(&format!("{above}\n\n{MIT_TEXT}\n{below}\n")), Text::Named("MIT"), "{above}{below}");
        }
        for above in ["Copyright (c) 2006-2013 James Graham, Geoffrey Sneddon, and\nother contributors", "Copyright (c) Letters, Inc. and affiliates. All rights reserved.", "This project is licensed under the MIT License.", "Copyright 2025 steve and ada <a@b.example>\nhttps://b.example/a", "2019 A, B und C", "   Copyright [yyyy] [name of copyright owner]"] {
            assert_eq!(known(&format!("{above}\n\n{MIT_TEXT}")), Text::Named("MIT"), "{above}");
        }
        let free = MIT_TEXT.replace(", subject to the following conditions:\n\nThe above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.", ".");
        assert_eq!(known(&free), Text::Named("MIT-0"));
        let noted = format!("Copyright 2025 A\n\n{}\n\n{}\n\nCopyright 2025 A\n\n{NOTE}", NOTE.replace("http www", "https://www."), long("Apache-2.0"));
        assert_eq!(known(&noted), Text::Named("Apache-2.0"));
        assert_eq!([known("MIT License\n\nYou may look at it."), known(""), known("© 2025 A. All rights reserved."), known(&"ü".repeat(9000))], [const { Text::Strange }; 4]);
    }

    #[test]
    fn a_license_with_something_added_is_another_one() {
        for text in [
            format!("{MIT_TEXT}\nThis is proprietary. All rights reserved. You may not use it at work, nor retain copies of it."),
            format!("\"Commons Clause\" License Condition v1.0\n\n{MIT_TEXT}"),
            format!("{MIT_TEXT}\n{}", "It is meant for schools. ".repeat(20)),
            format!("{MIT_TEXT}\n附加条款：本软件及其衍生作品仅供个人学习和研究使用，未经作者书面许可，任何人不得将其用于任何商业目的或提供给第三方。"),
            // Sentences without a word that takes something back.
            format!("{MIT_TEXT}\nPermission ends after thirty days of use. From then on it costs 100 dollars a month, to be paid to the maker."),
            format!("{MIT_TEXT}\nUse at work, in schools and by companies needs a paid licence. Ask the maker."),
            format!("{MIT_TEXT}\nWhoever earns money with this shares half of it with the maker."),
            format!("Copyright (c) 2025 A. Whoever earns money with this shares it, and a trial ends soon.\n\n{MIT_TEXT}"),
            // Beside a year, a name or an address, and in other languages.
            format!("Copyright (c) 2025 A. Whoever earns money with this shares half of it with A.\n\n{MIT_TEXT}"),
            format!("Copyright 2025 A. All texts made with it belong to A.\n\n{MIT_TEXT}"),
            format!("{MIT_TEXT}\nFrom 2026 on A owns all texts made with it."),
            format!("{MIT_TEXT}\nSee http://letters.example/terms for what holds beside this."),
            format!("Copyright (c) 2025 A. ALL TEXTS BELONG TO A.\n\n{MIT_TEXT}"),
            format!("Copyright (c) 2025 A. Wer damit Geld verdient, teilt es mit A.\n\n{MIT_TEXT}"),
            format!("Copyright (c) 2025 A. \u{4f7f}\u{7528}\u{8005}\u{9700}\u{4ed8}\u{8d39}\u{7ed9}\u{4f5c}\u{8005}\n\n{MIT_TEXT}"),
            // In the middle of it.
            MIT_TEXT.replace("THE SOFTWARE IS", "The Software shall be used for Good, not Evil.\n\nTHE SOFTWARE IS"),
            MIT_TEXT.replace("sublicense, and/or sell copies of the Software, and to permit", "and to permit"),
            format!("{MIT_TEXT}\n{MIT_TEXT}"),
            format!("{} Additional terms: ask first, and no work for others.", long("Apache-2.0")),
            // Only the note that leads to it, and a license that turns into another one years later.
            "\"Commons Clause\" License Condition v1.0\n\nLicensed under the Apache License, Version 2.0".into(),
        ] {
            assert_eq!(known(&text), Text::Changed, "{text}");
        }
        assert_eq!(known("Business Source License 1.1\n\nParameters\n\nChange License: Apache License, Version 2.0\n\nTerms"), Text::Strange);
        assert_eq!(known("Attribution-NonCommercial 4.0 International"), Text::Strange);
    }

    #[test]
    fn whose_word_counts_for_the_license() {
        let named = |name: &str| License::Named(name.into());
        let own = |path: &str| License::Own(path.into());
        assert_eq!(license(Some(("../LICENSE", Some(MIT_TEXT))), None, None), named("MIT"));
        assert_eq!(license(Some(("LICENSE.txt", Some("Ours alone."))), None, Some("MIT")), own("LICENSE.txt"));
        // GitHub knows more licenses than Luma, but its word does not make a changed one whole.
        assert_eq!(license(Some(("../LICENSE", Some("Something long."))), Some("EUPL-1.2"), None), named("EUPL-1.2"));
        assert_eq!(license(Some(("../LICENSE", Some("Something long."))), Some("NOASSERTION"), None), own("../LICENSE"));
        assert_eq!(license(Some(("../LICENSE", Some(&format!("\"Commons Clause\" License Condition v1.0\n{MIT_TEXT}")))), Some("MIT"), None), own("../LICENSE"));
        assert_eq!(license(Some(("../LICENSE", None)), Some("MIT"), Some("MIT")), License::Unchecked);
        assert_eq!(license(None, Some("MIT"), Some("\"Apache 2.0\"")), named("Apache-2.0, says its maker"));
        assert_eq!([license(None, Some("MIT"), Some("Complete terms in LICENSE.txt")), license(None, None, None)], [License::Missing, License::Missing]);
    }
}
