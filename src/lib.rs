mod fraction;
mod timecode_frames;

pub use fraction::Fraction;
pub use timecode_frames::TimecodeFrames;

pub use frame_rate::FrameRate;

use frame_rate::Ratio;
use serde::{Deserialize, Serialize};
use std::fmt::Display;
use std::str::FromStr;
use std::{string::ToString, time::Duration};

#[derive(Debug, Deserialize, Clone, PartialEq, Serialize)]
pub struct Timecode {
  hours: u8,
  minutes: u8,
  seconds: u8,
  fraction: Fraction,
}

impl Timecode {
  pub fn new(hours: u8, minutes: u8, seconds: u8, fraction: Fraction) -> Self {
    Self {
      hours,
      minutes,
      seconds,
      fraction,
    }
  }
}

impl From<(u32, FrameRate)> for Timecode {
  fn from((number_of_frames, frame_rate): (u32, FrameRate)) -> Self {
    let fps = Ratio::<u32>::from(frame_rate).round().to_integer();
    let total_seconds = number_of_frames / fps;
    let hours = total_seconds / 3600;
    let minutes = total_seconds / 60 % 60;
    let seconds = total_seconds % 60;
    let number_of_frames = number_of_frames % fps;

    let fraction = Fraction::Frames(TimecodeFrames::new(
      frame_rate,
      number_of_frames as u8,
      false,
      false,
    ));

    Self {
      hours: hours as u8,
      minutes: minutes as u8,
      seconds: seconds as u8,
      fraction,
    }
  }
}

impl FromStr for Timecode {
  type Err = String;

  fn from_str(str_timecode: &str) -> Result<Self, Self::Err> {
    let timecode = str_timecode
      .split(":")
      .map(|value| value.parse::<u8>().unwrap_or_default())
      .collect::<Vec<u8>>();

    if timecode.len() == 4 {
      Ok(Self {
        hours: timecode[0],
        minutes: timecode[1],
        seconds: timecode[2],
        fraction: Fraction::Frames(TimecodeFrames::new(
          FrameRate::_25_00,
          timecode[3],
          false,
          false,
        )),
      })
    } else {
      Err(format!("Invalid timecode: {}", str_timecode))
    }
  }
}

impl Timecode {
  pub fn parse_smpte_331m(data: &[u8], frame_rate: FrameRate) -> Option<Self> {
    if data.len() != 17 {
      return None;
    }
    match data[0] {
      0x81 => Timecode::parse_smpte_12m(&data[1..], frame_rate),
      _ => None,
    }
  }

  pub fn parse_smpte_12m(data: &[u8], frame_rate: FrameRate) -> Option<Self> {
    if data.len() < 4 {
      return None;
    }

    let mask_tens_2 = 0b0011_0000;
    let mask_tens_3 = 0b0111_0000;
    let color_frame = (data[0] & 0b1000_0000) != 0;
    let drop_frame = (data[0] & 0b0100_0000) != 0;

    let fraction = Fraction::Frames(TimecodeFrames::new(
      frame_rate,
      Self::get_number(data[0], mask_tens_2),
      drop_frame,
      color_frame,
    ));
    let seconds = Self::get_number(data[1], mask_tens_3);
    let minutes = Self::get_number(data[2], mask_tens_3);
    let hours = Self::get_number(data[3], mask_tens_2);

    Some(Self {
      hours,
      minutes,
      seconds,
      fraction,
    })
  }

  // used in STL format (EBU Tech 3264)
  pub fn from_ebu_smpte_time_and_control(data: &[u8; 4], frame_rate: FrameRate) -> Self {
    let fraction = Fraction::Frames(TimecodeFrames::new(frame_rate, data[3], false, false));

    Self {
      hours: data[0],
      minutes: data[1],
      seconds: data[2],
      fraction,
    }
  }

  fn get_number(data: u8, mask_tens: u8) -> u8 {
    let mask_unit = 0x0F;

    let tens = (data & mask_tens) >> 4;
    let unit = data & mask_unit;

    (10 * tens) + unit
  }
}

impl From<Duration> for Timecode {
  fn from(duration: Duration) -> Self {
    let remaining = duration.as_secs();
    let hours = (remaining / 3600) as u8;
    let remaining = remaining % 3600;
    let minutes = (remaining / 60) as u8;
    let seconds = (remaining % 60) as u8;
    let fraction = Fraction::MilliSeconds(duration.subsec_millis() as u16);

    Self {
      hours,
      minutes,
      seconds,
      fraction,
    }
  }
}

impl Timecode {
  pub fn hours(&self) -> u8 {
    self.hours
  }

  pub fn minutes(&self) -> u8 {
    self.minutes
  }

  pub fn seconds(&self) -> u8 {
    self.seconds
  }

  pub fn fraction(&self) -> &Fraction {
    &self.fraction
  }
}

impl Display for Timecode {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    let fraction = self.fraction.to_string();

    write!(
      f,
      "{:02}:{:02}:{:02}{}",
      self.hours, self.minutes, self.seconds, fraction
    )
  }
}

impl From<&Timecode> for f64 {
  fn from(timecode: &Timecode) -> Self {
    let duration = Ratio::<u64>::from(timecode);
    *duration.numer() as f64 / *duration.denom() as f64
  }
}

impl From<&Timecode> for Duration {
  fn from(timecode: &Timecode) -> Self {
    Duration::from_secs_f64(f64::from(timecode))
  }
}

impl From<&Timecode> for Ratio<u64> {
  fn from(timecode: &Timecode) -> Self {
    let minutes = u64::from(timecode.hours()) * 60 + u64::from(timecode.minutes());
    let seconds = minutes * 60 + u64::from(timecode.seconds());
    match timecode.fraction() {
      Fraction::Frames(frames) => {
        // Count labels at the nominal rate, then convert frames at the actual rate.
        let rate = Ratio::<u32>::from(frames.frame_rate());
        let nominal = u64::from(rate.round().to_integer());
        let mut count = seconds * nominal + u64::from(frames.number_of_frames());
        if frames.drop_frame() {
          let skipped = match frames.frame_rate() {
            FrameRate::_29_97 => 2,
            FrameRate::_59_94 => 4,
            _ => 0,
          };
          count -= skipped * (minutes - minutes / 10);
        }
        Ratio::new(count * u64::from(*rate.denom()), u64::from(*rate.numer()))
      }
      Fraction::MilliSeconds(ms) => Ratio::new(seconds * 1000 + u64::from(*ms), 1000),
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use num_traits::cast::ToPrimitive;

  #[test]
  fn timecode_from_frame() {
    let timecode = Timecode::from((24 * 60 * 60 * 10, FrameRate::_24_00));
    assert_eq!(timecode.hours(), 10);
    assert_eq!(timecode.minutes(), 0);
    assert_eq!(timecode.seconds(), 0);
    assert_eq!(
      timecode.fraction(),
      &Fraction::Frames(TimecodeFrames::new(FrameRate::_24_00, 0, false, false,))
    );

    let timecode = Timecode::from((24 * 60 * 60, FrameRate::_24_00));
    assert_eq!(timecode.hours(), 1);
    assert_eq!(timecode.minutes(), 0);
    assert_eq!(timecode.seconds(), 0);
    assert_eq!(
      timecode.fraction(),
      &Fraction::Frames(TimecodeFrames::new(FrameRate::_24_00, 0, false, false,))
    );

    let timecode = Timecode::from((24 * 60 * 60 - 1, FrameRate::_24_00));
    assert_eq!(timecode.hours(), 0);
    assert_eq!(timecode.minutes(), 59);
    assert_eq!(timecode.seconds(), 59);
    assert_eq!(
      timecode.fraction(),
      &Fraction::Frames(TimecodeFrames::new(FrameRate::_24_00, 23, false, false,))
    );

    let timecode = Timecode::from((24 * 60, FrameRate::_24_00));
    assert_eq!(timecode.hours(), 0);
    assert_eq!(timecode.minutes(), 1);
    assert_eq!(timecode.seconds(), 0);
    assert_eq!(
      timecode.fraction(),
      &Fraction::Frames(TimecodeFrames::new(FrameRate::_24_00, 0, false, false,))
    );

    let timecode = Timecode::from((24 * 60 - 1, FrameRate::_24_00));
    assert_eq!(timecode.hours(), 0);
    assert_eq!(timecode.minutes(), 0);
    assert_eq!(timecode.seconds(), 59);
    assert_eq!(
      timecode.fraction(),
      &Fraction::Frames(TimecodeFrames::new(FrameRate::_24_00, 23, false, false,))
    );

    let timecode = Timecode::from((24, FrameRate::_24_00));
    assert_eq!(timecode.hours(), 0);
    assert_eq!(timecode.minutes(), 0);
    assert_eq!(timecode.seconds(), 1);
    assert_eq!(
      timecode.fraction(),
      &Fraction::Frames(TimecodeFrames::new(FrameRate::_24_00, 0, false, false,))
    );

    let timecode = Timecode::from((23, FrameRate::_24_00));
    assert_eq!(timecode.hours(), 0);
    assert_eq!(timecode.minutes(), 0);
    assert_eq!(timecode.seconds(), 0);
    assert_eq!(
      timecode.fraction(),
      &Fraction::Frames(TimecodeFrames::new(FrameRate::_24_00, 23, false, false,))
    );

    let timecode = Timecode::from((25, FrameRate::_25_00));
    assert_eq!(timecode.hours(), 0);
    assert_eq!(timecode.minutes(), 0);
    assert_eq!(timecode.seconds(), 1);
    assert_eq!(
      timecode.fraction(),
      &Fraction::Frames(TimecodeFrames::new(FrameRate::_25_00, 0, false, false,))
    );

    let timecode = Timecode::from((24, FrameRate::_25_00));
    assert_eq!(timecode.hours(), 0);
    assert_eq!(timecode.minutes(), 0);
    assert_eq!(timecode.seconds(), 0);
    assert_eq!(
      timecode.fraction(),
      &Fraction::Frames(TimecodeFrames::new(FrameRate::_25_00, 24, false, false,))
    );

    let timecode = Timecode::from_ebu_smpte_time_and_control(&[10, 0, 0, 0], FrameRate::_25_00);
    assert_eq!(timecode.hours(), 10);
    assert_eq!(timecode.minutes(), 0);
    assert_eq!(timecode.seconds(), 0);
    assert_eq!(
      timecode.fraction(),
      &Fraction::Frames(TimecodeFrames::new(FrameRate::_25_00, 0, false, false,))
    );

    let timecode = Timecode::from_ebu_smpte_time_and_control(&[0, 10, 0, 0], FrameRate::_25_00);
    assert_eq!(timecode.hours(), 0);
    assert_eq!(timecode.minutes(), 10);
    assert_eq!(timecode.seconds(), 0);
    assert_eq!(
      timecode.fraction(),
      &Fraction::Frames(TimecodeFrames::new(FrameRate::_25_00, 0, false, false,))
    );

    let timecode = Timecode::from_ebu_smpte_time_and_control(&[0, 0, 10, 0], FrameRate::_25_00);
    assert_eq!(timecode.hours(), 0);
    assert_eq!(timecode.minutes(), 0);
    assert_eq!(timecode.seconds(), 10);
    assert_eq!(
      timecode.fraction(),
      &Fraction::Frames(TimecodeFrames::new(FrameRate::_25_00, 0, false, false,))
    );

    let timecode = Timecode::from_ebu_smpte_time_and_control(&[0, 0, 0, 10], FrameRate::_25_00);
    assert_eq!(timecode.hours(), 0);
    assert_eq!(timecode.minutes(), 0);
    assert_eq!(timecode.seconds(), 0);
    assert_eq!(
      timecode.fraction(),
      &Fraction::Frames(TimecodeFrames::new(FrameRate::_25_00, 10, false, false,))
    );
  }

  #[test]
  fn timecode_from_duration() {
    let timecode = Timecode::from(Duration::from_millis((2 * 60 + 5) * 1000 + 66));
    assert_eq!(timecode.hours(), 0);
    assert_eq!(timecode.minutes(), 2);
    assert_eq!(timecode.seconds(), 5);
    assert_eq!(timecode.fraction(), &Fraction::MilliSeconds(66));
  }

  #[test]
  fn ratio_from_timecode() {
    let timecode = Timecode::from((234, FrameRate::_25_00));
    let duration: Ratio<u64> = (&timecode).into();
    assert_eq!(duration, Ratio::new(234, 25));

    let timecode = Timecode::from(Duration::from_millis((2 * 60 + 5) * 1000 + 66));
    let duration: Ratio<u64> = (&timecode).into();
    assert_eq!(duration, Ratio::new((2 * 60 + 5) * 1000 + 66, 1000));
  }

  #[test]
  fn fractional_rate_durations() {
    for (rate, nominal) in [
      (FrameRate::_23_97, 24),
      (FrameRate::_24_97, 25),
      (FrameRate::_29_97, 30),
      (FrameRate::_59_94, 60),
    ] {
      for count in [1, nominal - 1, nominal, nominal * 3600 + 1] {
        let tc = Timecode::from((count, rate));
        let expected = Ratio::new(u64::from(count) * 1001, u64::from(nominal) * 1000);
        assert_eq!(Ratio::from(&tc), expected);
        assert_eq!(
          Duration::from(&tc),
          Duration::from_secs_f64(expected.to_f64().unwrap())
        );
      }
      let tc = Timecode::from((nominal, rate));
      assert_eq!(tc.to_string(), "00:00:01:00");
      assert_eq!(Duration::from(&tc), Duration::from_millis(1001));
    }
  }

  #[test]
  fn drop_frame_duration_skips_labels_except_every_tenth_minute() {
    for (rate, skip) in [(FrameRate::_29_97, 2), (FrameRate::_59_94, 4)] {
      let frames = |n| Fraction::Frames(TimecodeFrames::new(rate, n, true, false));
      let first_minute = Timecode::new(0, 1, 0, frames(skip));
      assert_eq!(Duration::from(&first_minute), Duration::from_millis(60_060));
      let tenth_minute = Timecode::new(0, 10, 0, frames(0));
      assert_eq!(
        Duration::from(&tenth_minute),
        Duration::from_micros(599_999_400)
      );
    }
  }

  #[test]
  fn duration_preserves_subseconds() {
    let duration = Duration::from_millis(125_066);
    assert_eq!(Duration::from(&Timecode::from(duration)), duration);
    let tc = Timecode::from((234, FrameRate::_25_00));
    assert_eq!(Duration::from(&tc), Duration::from_millis(9360));
  }

  #[test]
  fn timecode_from_frame_at_23_97_fps() {
    let timecode = Timecode::from((24 * 60 * 60 * 10, FrameRate::_23_97));
    assert_eq!(timecode.hours(), 10);
    assert_eq!(timecode.minutes(), 0);
    assert_eq!(timecode.seconds(), 0);
    assert_eq!(
      timecode.fraction(),
      &Fraction::Frames(TimecodeFrames::new(FrameRate::_23_97, 0, false, false,))
    );

    let timecode = Timecode::from((24 * 60 * 60, FrameRate::_23_97));
    assert_eq!(timecode.hours(), 1);
    assert_eq!(timecode.minutes(), 0);
    assert_eq!(timecode.seconds(), 0);
    assert_eq!(
      timecode.fraction(),
      &Fraction::Frames(TimecodeFrames::new(FrameRate::_23_97, 0, false, false,))
    );

    let timecode = Timecode::from((24 * 60 * 60 - 1, FrameRate::_23_97));
    assert_eq!(timecode.hours(), 0);
    assert_eq!(timecode.minutes(), 59);
    assert_eq!(timecode.seconds(), 59);
    assert_eq!(
      timecode.fraction(),
      &Fraction::Frames(TimecodeFrames::new(FrameRate::_23_97, 23, false, false,))
    );

    let timecode = Timecode::from((24 * 60, FrameRate::_23_97));
    assert_eq!(timecode.hours(), 0);
    assert_eq!(timecode.minutes(), 1);
    assert_eq!(timecode.seconds(), 0);
    assert_eq!(
      timecode.fraction(),
      &Fraction::Frames(TimecodeFrames::new(FrameRate::_23_97, 0, false, false,))
    );

    let timecode = Timecode::from((24 * 60 - 1, FrameRate::_23_97));
    assert_eq!(timecode.hours(), 0);
    assert_eq!(timecode.minutes(), 0);
    assert_eq!(timecode.seconds(), 59);
    assert_eq!(
      timecode.fraction(),
      &Fraction::Frames(TimecodeFrames::new(FrameRate::_23_97, 23, false, false,))
    );

    let timecode = Timecode::from((24, FrameRate::_23_97));
    assert_eq!(timecode.hours(), 0);
    assert_eq!(timecode.minutes(), 0);
    assert_eq!(timecode.seconds(), 1);
    assert_eq!(
      timecode.fraction(),
      &Fraction::Frames(TimecodeFrames::new(FrameRate::_23_97, 0, false, false,))
    );

    let timecode = Timecode::from((23, FrameRate::_23_97));
    assert_eq!(timecode.hours(), 0);
    assert_eq!(timecode.minutes(), 0);
    assert_eq!(timecode.seconds(), 0);
    assert_eq!(
      timecode.fraction(),
      &Fraction::Frames(TimecodeFrames::new(FrameRate::_23_97, 23, false, false,))
    );
  }
}
