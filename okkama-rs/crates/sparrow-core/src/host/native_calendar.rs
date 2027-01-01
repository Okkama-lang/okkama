//! Dates, times, durations and time zones (`runtime/calendar`, `runtime/time_zone`). The work is in runtime-core's
//! `calendar` and `time`; here it meets the values of the program.
use crate::host::*;
use okkama_runtime_abi::Native;
use okkama_runtime_core::native::{calendar, time};

pub(crate) fn handles(native: Native) -> bool {
    use Native::*;
    matches!(
        native,
        CalendarCalendarRead
            | CalendarCalendarWritten
            | CalendarInstantText
            | CalendarDurationRead
            | TimeZoneTimezoneVersion
            | TimeZoneTimezoneKnown
            | TimeZoneTimezoneOffset
            | TimeZoneTimezoneDaylight
            | TimeZoneTimezoneAbbreviation
            | TimeZoneTimezoneInstants
    )
}

impl Heap {
    /// An int that is in range of 64 bits; one beyond them is taken to their end.
    fn clamped(&self, slot: Slot) -> Result<i64, Error> {
        use num_traits::ToPrimitive;
        Ok(match self.integer_view(slot)? {
            crate::heap::Integer::Small(n) => n,
            crate::heap::Integer::Big(n) => n.to_i64().unwrap_or(if n.sign() == num_bigint::Sign::Minus { i64::MIN } else { i64::MAX }),
        })
    }

    /// Seconds after 1970 for a time zone. No change of the clocks is beyond the years of a calendar.
    fn zone_seconds(&self, slot: Slot) -> Result<i64, Error> {
        Ok(self.clamped(slot)?.clamp(-1 << 50, 1 << 50))
    }

    pub(crate) fn native_calendar(&mut self, native: Native, args: &[Slot]) -> Result<Outcome, Error> {
        use Native::*;
        let refused = |error: okkama_runtime_core::native::Error| Error(format!("Native invocation \"{}\" failed: {error:?}", native.symbol()));
        match native {
            CalendarCalendarRead => {
                let parts = self.clamped(args[2])?;
                let read = match calendar::read(self.text(args[0])?, self.text(args[1])?, parts) {
                    Ok(fields) => fields.into_iter().map(Slot::small).collect(),
                    Err(calendar::Fault::Text(at)) => vec![Slot::small(0), Slot::small(at as i64)],
                    Err(calendar::Fault::Pattern(at)) => vec![Slot::small(1), Slot::small(at as i64)],
                };
                self.allocate_array(read).map(Outcome::Value)
            }
            CalendarCalendarWritten => {
                let parts = self.clamped(args[1])?;
                let mut fields = [0; calendar::FIELDS];
                for (field, &arg) in fields.iter_mut().zip(&args[2..]) {
                    *field = self.clamped(arg)?;
                }
                let text = calendar::written(self.text(args[0])?, parts, &fields).unwrap_or_default();
                self.allocate_text(text).map(Outcome::Value)
            }
            CalendarInstantText => {
                let text = self.nanoseconds(args[0])?.and_then(|nanoseconds| calendar::instant_text(nanoseconds, self.clamped(args[1]).ok()?));
                self.allocate_text(text.unwrap_or_default()).map(Outcome::Value)
            }
            CalendarDurationRead => {
                let read = match calendar::duration(self.text(args[0])?) {
                    Ok(nanoseconds) => vec![self.allocate(BigInt::from(nanoseconds))?],
                    Err(at) => vec![Slot::small(0), Slot::small(at as i64)],
                };
                self.allocate_array(read).map(Outcome::Value)
            }
            TimeZoneTimezoneVersion => self.allocate_text(time::VERSION.into()).map(Outcome::Value),
            TimeZoneTimezoneKnown => Ok(Outcome::Value(Slot::boolean(time::zone_known(self.text(args[0])?)))),
            TimeZoneTimezoneOffset => {
                let offset = time::zone_at(self.text(args[0])?, self.zone_seconds(args[1])?, |offset, _, _| offset);
                Ok(Outcome::Value(Slot::small(offset.map_err(refused)?)))
            }
            TimeZoneTimezoneDaylight => {
                let daylight = time::zone_at(self.text(args[0])?, self.zone_seconds(args[1])?, |_, daylight, _| daylight);
                Ok(Outcome::Value(Slot::boolean(daylight.map_err(refused)?)))
            }
            TimeZoneTimezoneAbbreviation => {
                let name = time::zone_at(self.text(args[0])?, self.zone_seconds(args[1])?, |_, _, name| name.to_owned());
                self.allocate_text(name.map_err(refused)?).map(Outcome::Value)
            }
            TimeZoneTimezoneInstants => {
                let instants = time::zone_instants(self.text(args[0])?, self.zone_seconds(args[1])?).map_err(refused)?;
                let shape = instants.into_iter().map(Slot::small).collect();
                self.allocate_array(shape).map(Outcome::Value)
            }
            _ => Err(Error("invalid calendar provider".into())),
        }
    }

    /// An int as nanoseconds; `None` when it is beyond every calendar.
    pub(crate) fn nanoseconds(&self, slot: Slot) -> Result<Option<i128>, Error> {
        use num_traits::ToPrimitive;
        Ok(match self.integer_view(slot)? {
            crate::heap::Integer::Small(n) => Some(i128::from(n)),
            crate::heap::Integer::Big(n) => n.to_i128(),
        })
    }
}
