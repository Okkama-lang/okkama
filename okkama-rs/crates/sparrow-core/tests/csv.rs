//! `sparrow_core::csv` (#1714): the grammar, the failures with their places, the limits, and that a text cut anywhere
//! reads as it does whole.
use sparrow_core::csv::{Failure, Fault, Limits, Parser, Table, Writer};

const WIDE: Limits = Limits { total: usize::MAX, rows: usize::MAX, row: usize::MAX, columns: usize::MAX, field: usize::MAX };

fn listed(table: &Table) -> Vec<Vec<String>> {
    (0..table.rows()).map(|row| table.fields(row).map(|field| field.into_owned()).collect()).collect()
}

fn whole(text: &str) -> Vec<Vec<String>> {
    let table = Parser::new(",", "\"", WIDE).whole(text.as_bytes());
    assert_eq!(table.failure, None, "{text:?}");
    listed(&table)
}

fn fault(text: &[u8], limits: Limits) -> (Fault, usize, usize, usize) {
    let Failure { fault, offset, line, column } =
        Parser::new(",", "\"", limits).whole(text).failure.unwrap_or_else(|| panic!("{text:?} is read"));
    (fault, offset, line, column)
}

/// The rows and the failure of a text that comes in pieces of the given sizes, the last one repeated.
fn pieces(text: &[u8], sizes: &[usize], delimiter: &str, quote: &str, limits: Limits) -> (Vec<Vec<String>>, Option<Failure>) {
    let mut parser = Parser::new(delimiter, quote, limits);
    let (mut rows, mut at, mut turn) = (Vec::new(), 0, 0);
    loop {
        let size = sizes[turn.min(sizes.len() - 1)].min(text.len() - at);
        let table = parser.feed(&text[at..at + size]);
        rows.extend(listed(&table));
        if table.failure.is_some() || parser.ended() {
            let again = parser.feed(b"more,rows\n");
            assert_eq!((again.rows(), again.failure), (0, table.failure), "what has ended stays ended");
            return (rows, table.failure);
        }
        at += size;
        turn += 1;
    }
}

#[test]
fn rows_and_fields() {
    let none: Vec<Vec<String>> = Vec::new();
    assert_eq!(whole(""), none);
    assert_eq!(whole("a,b\r\nc,d\n"), [["a", "b"], ["c", "d"]]);
    assert_eq!(whole("a,b\nc,d"), [["a", "b"], ["c", "d"]], "the last line end may be missing");
    assert_eq!(whole("a,\n,"), [["a", ""], ["", ""]]);
    assert_eq!(whole("\"a,\"\"b\"\"\r\nc\",d\n"), [["a,\"b\"\r\nc", "d"]]);
    assert_eq!(whole("\"\"\"\"\n\"\""), [["\""], [""]]);
    assert_eq!(whole("a\n\n\r\nb\n"), [vec!["a"], vec![], vec![], vec!["b"]], "a blank line has no fields");
    assert_eq!(whole("\u{feff}a,\u{feff}b\n"), [["a", "\u{feff}b"]], "only the first mark is skipped");
    assert_eq!(whole("\u{feff}"), none);
    assert_eq!(whole("\u{feff}\"a,b\"\n"), [["a,b"]], "a quote after the mark");
}

#[test]
fn failures_name_their_place() {
    assert_eq!(fault(b"a,b\nc,d\"e", WIDE), (Fault::Quote, 7, 2, 4));
    assert_eq!(fault("é,\"x\"y\n".as_bytes(), WIDE), (Fault::AfterQuote, 6, 1, 6));
    assert_eq!(fault(b"a\n\"b\nc\nd", WIDE), (Fault::Unclosed, 2, 2, 1), "the quote that opens the field");
    assert_eq!(fault(b"a\rb", WIDE), (Fault::Return, 1, 1, 2));
    assert_eq!(fault(b"a\r", WIDE), (Fault::Return, 1, 1, 2));
    assert_eq!(fault(b"ab\n\xc3(", WIDE), (Fault::Encoding, 3, 2, 1));
    assert_eq!(fault(b"ab\n\xc3", WIDE), (Fault::Encoding, 3, 2, 1), "a character cut by the end");
    assert_eq!(fault("\u{feff}a\"".as_bytes(), WIDE), (Fault::Quote, 4, 1, 2), "the mark has no column");
    let table = Parser::new(",", "\"", WIDE).whole(b"a\nb\nc\"");
    assert_eq!(listed(&table), [["a"], ["b"]], "the rows before it stay");
}

#[test]
fn limits() {
    let narrow = |limits: Limits, text: &str| Parser::new(",", "\"", limits).whole(text.as_bytes()).failure.map(|f| f.fault);
    let total = Limits { total: 4, ..WIDE };
    assert_eq!((narrow(total, "a,b\n"), narrow(total, "a,b\nc")), (None, Some(Fault::Total)));
    let rows = Limits { rows: 2, ..WIDE };
    assert_eq!((narrow(rows, "a\nb\n"), narrow(rows, "a\nb\nc"), narrow(rows, "a\n\n\n")), (None, Some(Fault::Rows), Some(Fault::Rows)));
    let row = Limits { row: 5, ..WIDE };
    assert_eq!((narrow(row, "aa,bb\naa,bb"), narrow(row, "aa,bbb\n")), (None, Some(Fault::Row)));
    let columns = Limits { columns: 2, ..WIDE };
    assert_eq!((narrow(columns, "a,b\n"), narrow(columns, "a,b,\n")), (None, Some(Fault::Columns)));
    let field = Limits { field: 2, ..WIDE };
    assert_eq!((narrow(field, "ab,\"cd\"\n"), narrow(field, "abc")), (None, Some(Fault::Field)));

    // A stream is stopped inside a field or a row that never ends.
    let endless = |limits, start: &str| {
        let mut parser = Parser::new(",", "\"", limits);
        parser.feed(start.as_bytes());
        (0..100).find_map(|_| parser.feed(b"xxxxxxxxxx").failure).map(|failure| failure.fault)
    };
    assert_eq!(endless(Limits { field: 64, ..WIDE }, "a,\""), Some(Fault::Field));
    assert_eq!(endless(Limits { row: 64, ..WIDE }, "a,\""), Some(Fault::Row));
    assert_eq!(endless(Limits { total: 64, ..WIDE }, "a,"), Some(Fault::Total));
}

#[test]
fn a_text_reads_the_same_in_any_pieces() {
    let texts: &[(&str, &str, &str)] = &[
        (",", "\"", "\u{feff}name,note\r\nAda,\"x, \"\"y\"\"\r\nz\"\n\n\"\",é😀\r\nlast,"),
        ("😀", "§", "a😀§b§§§\nπ😃§\n"),
        ("§", "¨", "a§b\n¨§¨¨¨§©\r\n"),
        (";", "'", "a;'b\n'';';c\r\n;\r\n"),
        (",", "\"", "ok,1\r\nbad\"quote,2\n"),
        (",", "\"", "ok,1\r\n\"bad\"quote,2\n"),
        (",", "\"", "ok,1\r\n\"never closed\r\n,2\n"),
        (",", "\"", "ok\r\nreturn\ralone\n"),
    ];
    for (delimiter, quote, text) in texts {
        let table = Parser::new(delimiter, quote, WIDE).whole(text.as_bytes());
        let expected = (listed(&table), table.failure);
        for cut in 1..text.len() {
            assert_eq!(pieces(text.as_bytes(), &[cut, text.len()], delimiter, quote, WIDE), expected, "{text:?} cut at {cut}");
        }
        for size in 1..5 {
            assert_eq!(pieces(text.as_bytes(), &[size], delimiter, quote, WIDE), expected, "{text:?} by {size}");
        }
    }
    let broken = b"a,b\n\xe2\x82(\n";
    let table = Parser::new(",", "\"", WIDE).whole(broken);
    for size in 1..5 {
        assert_eq!(pieces(broken, &[size], ",", "\"", WIDE), (listed(&table), table.failure));
    }
}

#[test]
fn what_is_written_reads_back() {
    let parts = ["", "a", ",", "\"", "\n", "\r", "\r\n", " x ", "é", "\u{feff}", ";", "'", "§", "¨"];
    let mut rows: Vec<Vec<String>> = Vec::new();
    for a in parts {
        rows.push(vec![a.into()]);
        for b in parts {
            rows.push(vec![a.into(), b.into(), format!("{b}{a}{b}")]);
        }
    }
    for (delimiter, quote) in [(",", "\""), (";", "'"), ("§", "¨"), ("\t", "\"")] {
        for ending in ["\n", "\r\n"] {
            // Every row alone too: each is then the first of its text.
            for sample in rows.chunks(rows.len()).chain(rows.chunks(1)) {
                let mut writer = Writer::new(delimiter, quote, ending);
                for row in sample {
                    row.iter().for_each(|field| writer.field(field));
                    writer.end_row();
                }
                let text = writer.finish();
                let table = Parser::new(delimiter, quote, WIDE).whole(text.as_bytes());
                assert_eq!((listed(&table), table.failure), (sample.to_vec(), None), "{text:?}");
            }
        }
    }
}
