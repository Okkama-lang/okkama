//! `runtime/csv` (#1714): `crate::csv`'s tables and parsers as leaf handles. A table is immutable and shared by the
//! rows read from it; a parser of a stream holds the row it is in.
use crate::csv::{Limits, Parser, Table, Writer};
use crate::host::*;
use okkama_runtime_abi::{Native, NativeFailure};
use std::{cell::RefCell, rc::Rc};

#[derive(Debug, Clone)]
pub(crate) enum CsvHandle {
    Table(Rc<Table>),
    Parser(Rc<RefCell<Parser>>),
}

pub(crate) fn handles(native: Native) -> bool {
    native.symbol().starts_with("runtime/csv@1::")
}

impl Heap {
    pub(crate) fn native_csv(&mut self, native: Native, args: &[Slot]) -> Result<Outcome, Error> {
        match self.csv_invoke(native, args) {
            Ok(value) => Ok(Outcome::Value(value)),
            Err(ProviderError::Engine(error)) => Err(error),
            Err(ProviderError::Native(failure)) => {
                let payload = self.native_failure_new(failure)?;
                self.failure_new(crate::host::FailureKind::Native(payload)).map(Outcome::Failure)
            }
        }
    }

    fn csv_handle(&self, value: Slot) -> Result<&CsvHandle, Error> {
        if value.kind() == HANDLE
            && let Handle::Csv(state) = self.handles.get(value.bits)?
        {
            return Ok(state);
        }
        Err(Error("expected native CSV handle".into()))
    }

    fn csv_table(&self, value: Slot) -> Result<Rc<Table>, Error> {
        match self.csv_handle(value)? {
            CsvHandle::Table(table) => Ok(table.clone()),
            CsvHandle::Parser(_) => Err(Error("expected a CsvTableState".into())),
        }
    }

    fn csv_new(&mut self, handle: CsvHandle) -> Result<Slot, Error> {
        if let CsvHandle::Table(table) = &handle {
            let bytes = table.footprint();
            self.core_mut().charge_external(bytes);
        }
        Ok(Slot { tag: HANDLE, bits: self.handles.allocate(Handle::Csv(handle))? })
    }

    fn csv_text(&mut self, text: &str) -> Slot {
        Slot { bits: self.core_mut().allocate_text(text), tag: STR }
    }

    /// The fields of a row; a blank line is one empty field.
    fn csv_row(&mut self, table: &Table, row: usize) -> Result<Slot, Error> {
        let mut fields: Vec<Slot> = table.fields(row).map(|field| self.csv_text(&field)).collect();
        if fields.is_empty() {
            fields.push(self.csv_text(""));
        }
        self.allocate_array(fields)
    }

    fn csv_invoke(&mut self, native: Native, args: &[Slot]) -> Result<Slot, ProviderError> {
        use Native::*;
        let invalid = |message: &str| {
            ProviderError::Native(NativeFailure {
                domain: "core.csv".into(),
                code: "invalid_input".into(),
                operation: native.symbol().into(),
                message: message.into(),
            })
        };
        let index = |heap: &Heap, value: Slot, len: usize| -> Result<usize, ProviderError> {
            heap.int64(value)?
                .and_then(|n| usize::try_from(n).ok())
                .filter(|n| *n < len)
                .ok_or_else(|| invalid("the CSV row is outside the table"))
        };
        // A limit past an int64 is no limit.
        let parser = |heap: &Heap, args: &[Slot]| -> Result<Parser, ProviderError> {
            let limits = heap.elements(args[2])?;
            let limit = |at: usize| -> Result<usize, ProviderError> {
                let slot = *limits.get(at).ok_or_else(|| invalid("a CSV parser takes five limits"))?;
                Ok(heap.int64(slot)?.map_or(usize::MAX, |n| usize::try_from(n).unwrap_or(0)))
            };
            let limits = Limits { total: limit(0)?, rows: limit(1)?, row: limit(2)?, columns: limit(3)?, field: limit(4)? };
            let (delimiter, quote) = (heap.text(args[0])?, heap.text(args[1])?);
            if delimiter.chars().count() != 1 || quote.chars().count() != 1 {
                return Err(invalid("a CSV delimiter and quote are one character each"));
            }
            Ok(Parser::new(delimiter, quote, limits))
        };
        let value = match native {
            CsvCsvTable | CsvCsvBytesTable => {
                let parser = parser(self, &args[1..])?;
                let table = if native == CsvCsvTable {
                    parser.whole(self.text(args[0])?.as_bytes())
                } else {
                    parser.whole(&self.byte_slice(args[0])?)
                };
                self.csv_new(CsvHandle::Table(Rc::new(table)))?
            }
            CsvCsvParser => {
                let parser = parser(self, args)?;
                self.csv_new(CsvHandle::Parser(Rc::new(RefCell::new(parser))))?
            }
            CsvCsvFeed => {
                let CsvHandle::Parser(parser) = self.csv_handle(args[0])?.clone() else {
                    return Err(ProviderError::Engine(Error("expected a CsvParserState".into())));
                };
                let table = parser.borrow_mut().feed(&self.byte_slice(args[1])?);
                self.csv_new(CsvHandle::Table(Rc::new(table)))?
            }
            CsvCsvEnded => match self.csv_handle(args[0])? {
                CsvHandle::Parser(parser) => Slot::boolean(parser.borrow().ended()),
                CsvHandle::Table(_) => return Err(ProviderError::Engine(Error("expected a CsvParserState".into()))),
            },
            CsvCsvFailure => {
                let message = self.csv_table(args[0])?.failure.map_or("", |failure| failure.fault.message());
                self.csv_text(message)
            }
            CsvCsvFailurePlace => {
                let place = self.csv_table(args[0])?.failure.map_or([0; 4], |failure| {
                    [failure.offset, failure.line, failure.column, usize::from(failure.fault.limit())]
                });
                self.allocate_array(place.iter().map(|n| Slot::small(*n as i64)).collect())?
            }
            CsvCsvSize => Slot::small(self.csv_table(args[0])?.rows() as i64),
            CsvCsvFilled => {
                let table = self.csv_table(args[0])?;
                let from = index(self, args[1], table.rows() + 1)?;
                Slot::small(table.filled(from).unwrap_or(table.rows()) as i64)
            }
            CsvCsvRow => {
                let table = self.csv_table(args[0])?;
                let row = index(self, args[1], table.rows())?;
                self.csv_row(&table, row)?
            }
            CsvCsvField => {
                let table = self.csv_table(args[0])?;
                let row = index(self, args[1], table.rows())?;
                let column = self.int64(args[2])?.and_then(|n| usize::try_from(n).ok()).unwrap_or(usize::MAX);
                self.csv_text(&table.field(row, column).unwrap_or_default())
            }
            CsvCsvWritten => {
                let (delimiter, quote, ending) =
                    (self.text(args[1])?, self.text(args[2])?, self.text(args[3])?);
                if delimiter.is_empty() || quote.is_empty() {
                    return Err(invalid("a CSV delimiter and quote are one character each"));
                }
                let mut writer = Writer::new(delimiter, quote, ending);
                for row in self.elements(args[0])? {
                    for field in self.elements(row)? {
                        writer.field(self.text(field)?);
                    }
                    writer.end_row();
                }
                let text = writer.finish();
                self.csv_text(&text)
            }
            _ => return Err(ProviderError::Engine(Error("unsupported CSV native".into()))),
        };
        Ok(value)
    }
}
