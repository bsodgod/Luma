//! Tables and charts that a model hands over with its tool `show`: words and numbers, which Luma draws itself.

use super::Kind;
use crate::omp::plain;
use serde_json::{Value, json};

const ROWS: usize = 2000;
const COLUMNS: usize = 12;
/// A file of the person's may have more columns than what a model shows.
const WIDEST: usize = 40;
/// More bars than this nobody compares, and more than three lines nobody tells apart.
const BARS: usize = 60;
const SERIES: usize = 3;
const CELL: usize = 500;
const TITLE: usize = 120;
/// All cells together, in bytes.
const ALL: usize = 1 << 20;

pub const ABOUT: &str = "Shows the person a table or a chart under your answer, drawn by Luma. Use it for numbers that are worth comparing, for a course over time, and for lists with several columns. Not for what fits in a sentence. \
The first column has the names (bars) or the steps in their order, such as dates (line). The others have numbers. At most 2,000 rows and 12 columns; a chart has 1 to 3 columns of numbers, and bars have at most 60 rows.";

pub fn takes() -> Value {
    json!({ "type": "object", "properties": {
        "kind": { "type": "string", "enum": ["table", "bars", "line"] },
        "title": { "type": "string", "description": "What it shows, in a few words" },
        "columns": { "type": "array", "items": { "type": "string" }, "description": "The names of the columns, with the unit if there is one" },
        "rows": { "type": "array", "items": { "type": "array", "items": { "type": ["string", "number", "null"] } }, "description": "Each row has one cell for each column. null leaves it empty" },
    }, "required": ["kind", "title", "columns", "rows"] })
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    pub kind: Kind,
    pub title: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

/// What stands in a cell, in one line and with nothing hidden in it.
fn words(value: &Value, most: usize) -> String {
    let text = match value {
        Value::Null => String::new(),
        Value::String(text) => plain(&text.split_whitespace().collect::<Vec<_>>().join(" ")),
        other => other.to_string(),
    };
    if text.chars().nth(most).is_some() { text.chars().take(most - 1).chain(['…']).collect() } else { text }
}

/// The number in a cell, if there is one: "1,204.5", "41 %" and "$12" count too.
pub fn number(cell: &str) -> Option<f64> {
    let bare = cell.trim().trim_start_matches(['$', '€', '£', '~']).trim_end_matches(['%', '€', '$']).trim();
    let whole = bare.split('.').next().unwrap_or_default().trim_start_matches(['-', '+', '−']);
    let grouped = whole.contains(',') && whole.split(',').skip(1).all(|part| part.len() == 3);
    let text = if grouped { bare.replace(',', "") } else { bare.to_string() }.replace('−', "-");
    // Beyond this the way from the lowest to the highest number is no number any more.
    text.parse().ok().filter(|n: &f64| n.abs() < 1e100 && !text.contains(['i', 'n', 'I', 'N']))
}

/// What a model wants to show, or what it has to change about it.
pub fn read(args: &Value) -> Result<Table, String> {
    let kind = match args["kind"].as_str().unwrap_or_default() {
        "table" => Kind::Table,
        "bars" => Kind::Bars,
        "line" => Kind::Line,
        _ => return Err("Give a kind: \"table\", \"bars\" or \"line\".".into()),
    };
    let title = words(&args["title"], TITLE);
    let columns: Vec<String> = args["columns"].as_array().into_iter().flatten().map(|c| words(c, TITLE)).collect();
    if title.is_empty() || columns.is_empty() || columns.len() > COLUMNS {
        return Err(format!("Give a title, and the names of 1 to {COLUMNS} columns."));
    }
    let given = args["rows"].as_array().filter(|r| !r.is_empty()).ok_or("There are no rows to show.")?;
    let most = if kind == Kind::Bars { BARS } else { ROWS };
    if given.len() > most {
        return Err(format!("{} rows are too many. {} at most {most}, so show the ones that matter, or put them together.", given.len(), if kind == Kind::Bars { "Bars take" } else { "It takes" }));
    }
    let mut rows = Vec::with_capacity(given.len());
    for (i, row) in given.iter().enumerate() {
        let mut cells: Vec<String> = match row {
            Value::Array(cells) => cells.iter().map(|c| words(c, CELL)).collect(),
            // Many models write a row as an object.
            Value::Object(named) => columns.iter().map(|c| named.get(c).map_or_else(String::new, |v| words(v, CELL))).collect(),
            _ => return Err(format!("Row {} is no list of cells.", i + 1)),
        };
        if cells.len() > columns.len() {
            return Err(format!("Row {} has {} cells, and there are {} columns.", i + 1, cells.len(), columns.len()));
        }
        cells.resize(columns.len(), String::new());
        rows.push(cells);
    }
    if rows.iter().flatten().map(String::len).sum::<usize>() > ALL {
        return Err("This is too much text for a table. Show less of it, or write it into a file.".into());
    }
    let table = Table { kind, title, columns, rows };
    if kind != Kind::Table {
        fits_a_chart(&table)?;
    }
    Ok(table)
}

fn fits_a_chart(table: &Table) -> Result<(), String> {
    if !(2..=SERIES + 1).contains(&table.columns.len()) {
        return Err(format!("A chart takes a first column with names and 1 to {SERIES} columns of numbers. Use kind \"table\" for more."));
    }
    if table.kind == Kind::Line && table.rows.len() < 2 {
        return Err("A line needs at least two rows.".into());
    }
    for (i, row) in table.rows.iter().enumerate() {
        if let Some((c, cell)) = row.iter().enumerate().skip(1).find(|(_, cell)| !cell.is_empty() && number(cell).is_none()) {
            return Err(format!("\"{cell}\" in row {} of \"{}\" is no number. Give the number alone, leave the cell empty, or use kind \"table\".", i + 1, table.columns[c]));
        }
    }
    if table.rows.iter().all(|row| row[1..].iter().all(String::is_empty)) { Err("There are no numbers in it.".into()) } else { Ok(()) }
}

/// It for a spreadsheet. What a program there would take for a formula gets a sign in front that keeps it text.
pub fn csv(columns: &[String], rows: &[Vec<String>], between: char) -> String {
    let cell = |text: &String| {
        let text = if text.starts_with(['=', '+', '-', '@', '\t']) && number(text).is_none() { format!("'{text}") } else { text.clone() };
        if text.contains([',', '"', ';', '\n', between]) { format!("\"{}\"", text.replace('"', "\"\"")) } else { text }
    };
    let line = |cells: &[String]| cells.iter().map(cell).collect::<Vec<_>>().join(&between.to_string()) + "\r\n";
    // The mark at the start tells a spreadsheet that this is UTF-8. On the way through the clipboard it is not needed.
    let mark = if between == ',' { "\u{FEFF}" } else { "" };
    std::iter::once(mark.to_string()).chain([line(columns)]).chain(rows.iter().map(|r| line(r))).collect()
}

/// The rows of a file in which commas, semicolons or tabs stand between the cells. The first line has the names. Without
/// its last line if the text is `cut` there. Says at the end whether these are all rows of the file.
pub fn from_csv(text: &str, cut: bool) -> Option<(Vec<String>, Vec<Vec<String>>, bool)> {
    let text = if cut { text.rsplit_once('\n')?.0 } else { text };
    let first = text.lines().next()?;
    let between = [',', ';', '\t'].into_iter().max_by_key(|c| first.matches(*c).count())?;
    let (mut rows, mut cell, mut quoted) = (vec![vec![]], String::new(), false);
    let mut signs = text.trim_end().chars().peekable();
    while let Some(c) = signs.next() {
        match c {
            '"' if quoted && signs.peek() == Some(&'"') => cell.extend(signs.next()),
            '"' if quoted || cell.is_empty() => quoted = !quoted,
            c if c == between && !quoted => rows.last_mut()?.push(std::mem::take(&mut cell)),
            '\n' if !quoted => {
                rows.last_mut()?.push(std::mem::take(&mut cell));
                rows.push(vec![]);
            }
            '\r' if !quoted => {}
            c => cell.push(c),
        }
    }
    rows.last_mut()?.push(cell);
    let columns = rows.remove(0);
    let sound = (2..=WIDEST).contains(&columns.len()) && !rows.is_empty() && rows.iter().all(|r| r.len() <= columns.len());
    let whole = !cut && rows.len() <= ROWS;
    rows.truncate(ROWS);
    rows.iter_mut().for_each(|r| r.resize(columns.len(), String::new()));
    sound.then_some((columns, rows, whole))
}

/// It for a note.
pub fn markdown(columns: &[String], rows: &[Vec<String>]) -> String {
    let line = |cells: Vec<String>| format!("| {} |\n", cells.join(" | "));
    let cells = |row: &[String]| line(row.iter().map(|c| c.replace('\\', "\\\\").replace('|', "\\|").replace('<', "&lt;")).collect());
    cells(columns) + &line(vec!["---".into(); columns.len()]) + &rows.iter().map(|r| cells(r)).collect::<String>()
}

#[cfg(test)]
mod tests {
    use super::super::Kind;
    use super::{csv, from_csv, markdown, number, read};
    use serde_json::{Value, json};

    fn ask(kind: &str, columns: usize, rows: Vec<Value>) -> Result<super::Table, String> {
        read(&json!({ "kind": kind, "title": "T", "columns": (0..columns).map(|i| format!("c{i}")).collect::<Vec<_>>(), "rows": rows }))
    }

    #[test]
    fn what_a_model_shows_has_limits() {
        let row = |n: usize| json!(vec![1; n]);
        assert!(ask("table", 12, vec![row(12); 2000]).is_ok() && ask("line", 4, vec![row(4); 2000]).is_ok() && ask("bars", 2, vec![row(2); 60]).is_ok());
        assert!(ask("table", 13, vec![row(13)]).unwrap_err().contains("1 to 12 columns"));
        assert!(ask("table", 2, vec![row(2); 2001]).unwrap_err().contains("at most 2000"));
        assert!(ask("bars", 2, vec![row(2); 61]).unwrap_err().contains("at most 60"));
        assert!(ask("line", 5, vec![row(5); 9]).unwrap_err().contains("1 to 3 columns"));
        assert!(ask("line", 2, vec![row(2)]).is_err() && ask("bars", 1, vec![row(1)]).is_err());
        assert!(ask("table", 2, vec![]).is_err() && ask("table", 2, vec![row(3)]).unwrap_err().contains("Row 1 has 3 cells"));
        assert!(ask("pie", 2, vec![row(2)]).is_err() && read(&json!({})).is_err() && read(&json!("x")).is_err());
        assert!(ask("table", 12, vec![json!(vec!["x".repeat(499); 12]); 300]).unwrap_err().contains("too much text"));
        assert!(ask("table", 1, vec![json!([{ "a": 1 }]), json!(["y".repeat(900)])]).unwrap().rows[1][0].chars().count() == 500);
    }

    #[test]
    fn a_chart_needs_numbers() {
        assert_eq!(ask("bars", 2, vec![json!(["a", "n/a"])]).unwrap_err(), "\"n/a\" in row 1 of \"c1\" is no number. Give the number alone, leave the cell empty, or use kind \"table\".");
        assert!(ask("bars", 2, vec![json!(["a", null])]).unwrap_err().contains("no numbers"));
        let t = ask("line", 3, vec![json!(["Jan", 1, "2.5 %"]), json!(["Feb", null]), json!({ "c0": "Mar", "c2": 3 })]).unwrap();
        assert_eq!((t.kind, t.rows), (Kind::Line, vec![vec!["Jan".into(), "1".into(), "2.5 %".into()], vec!["Feb".into(), String::new(), String::new()], vec!["Mar".into(), String::new(), "3".to_string()]]));
        for (cell, is) in [("41", 41.), ("-3.5", -3.5), ("−3", -3.), ("1,204,000.5", 1_204_000.5), ("41 %", 41.), ("$12", 12.), ("12 €", 12.), ("1e3", 1000.)] {
            assert_eq!(number(cell), Some(is), "{cell}");
        }
        for cell in ["", "a", "1,2", "NaN", "inf", "1 2", "3 of 4", "1e308", "2026-01-01", "0x10", "%"] {
            assert_eq!(number(cell), None, "{cell}");
        }
    }

    #[test]
    fn a_file_with_a_table_is_read() {
        let read = |text: &str| from_csv(text, false).map(|(columns, rows, _)| (columns.join("|"), rows.iter().map(|r| r.join("|")).collect::<Vec<_>>()));
        assert_eq!(read("a,b\r\n1,\"x, \"\"y\"\"\nz\"\r\n2\r\n"), Some(("a|b".into(), vec!["1|x, \"y\"\nz".into(), "2|".into()])));
        assert_eq!(read("a;b\n1,5;2"), Some(("a|b".into(), vec!["1,5|2".into()])));
        // One that is not all here says so, and the line that was cut is not shown.
        let long = format!("a,b\n{}", "1,2\n".repeat(2500));
        let (_, rows, whole) = from_csv(&long, false).unwrap();
        assert!(rows.len() == 2000 && !whole);
        let (_, rows, whole) = from_csv("a,b\n1,2\n3,", true).unwrap();
        assert!(rows == [["1", "2"]] && !whole && from_csv("a,b\n1,2", false).unwrap().2);
        // Text that is no table is shown as it is.
        for text in ["", "a,b", "one\ntwo", "a,b\n1,2,3"] {
            assert_eq!(read(text), None, "{text}");
        }
    }

    #[test]
    fn cells_hide_nothing_and_run_nothing() {
        let t = ask("table", 2, vec![json!(["a\u{202E}b\n c", "=1+1"]), json!(["-5", "a \"b\", c|<b>"])]).unwrap();
        assert_eq!(t.rows[0][0], "a<U+202E>b c");
        let wide = csv(&t.columns, &t.rows, ',');
        assert_eq!(wide, "\u{FEFF}c0,c1\r\na<U+202E>b c,'=1+1\r\n-5,\"a \"\"b\"\", c|<b>\"\r\n");
        assert_eq!(markdown(&t.columns, &t.rows[1..]), "| c0 | c1 |\n| --- | --- |\n| -5 | a \"b\", c\\|&lt;b> |\n");
    }
}
