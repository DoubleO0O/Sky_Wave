use crate::{MidiEvent, MidiEventKind, MidiFile, Sample, Tick, TimingError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TempoChange {
    pub tick: Tick,
    pub microseconds_per_quarter: u32,
}
impl TempoChange {
    pub fn new(tick: Tick, microseconds_per_quarter: u32) -> Self {
        Self {
            tick,
            microseconds_per_quarter,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TempoMap {
    ppqn: u16,
    sample_rate: u32,
    changes: Vec<TempoChange>,
}
impl TempoMap {
    pub fn new(
        ppqn: u16,
        sample_rate: u32,
        mut changes: Vec<TempoChange>,
    ) -> Result<Self, TimingError> {
        if ppqn == 0 {
            return Err(TimingError::InvalidPpqn);
        }
        if sample_rate == 0 {
            return Err(TimingError::InvalidSampleRate);
        }
        for change in &changes {
            if change.microseconds_per_quarter == 0 || change.microseconds_per_quarter > 0x00ff_ffff
            {
                return Err(TimingError::Overflow);
            }
        }
        changes.sort_by_key(|change| change.tick);
        let mut compacted: Vec<TempoChange> = Vec::with_capacity(changes.len() + 1);
        for change in changes {
            if let Some(last) = compacted.last_mut() {
                if last.tick == change.tick {
                    *last = change;
                    continue;
                }
            }
            compacted.push(change);
        }
        if compacted
            .first()
            .map(|change| change.tick.0 != 0)
            .unwrap_or(true)
        {
            compacted.insert(0, TempoChange::new(Tick(0), 500_000));
        }
        Ok(Self {
            ppqn,
            sample_rate,
            changes: compacted,
        })
    }
    pub fn from_file(file: &MidiFile, sample_rate: u32) -> Result<Self, TimingError> {
        let ppqn = file
            .division
            .ppqn()
            .ok_or(TimingError::UnsupportedTimeDivision)?;
        let changes = file
            .tracks
            .iter()
            .flat_map(|track| track.events.iter())
            .filter_map(|event| match event.kind {
                MidiEventKind::Tempo {
                    microseconds_per_quarter,
                } => Some(TempoChange::new(event.tick, microseconds_per_quarter)),
                _ => None,
            })
            .collect();
        Self::new(ppqn, sample_rate, changes)
    }
    pub fn ppqn(&self) -> u16 {
        self.ppqn
    }
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
    pub fn changes(&self) -> &[TempoChange] {
        &self.changes
    }
    pub fn ticks_to_samples(&self, tick: Tick) -> Result<Sample, TimingError> {
        let mut previous_tick = 0u64;
        let mut tempo = 500_000u32;
        let mut numerator = 0u128;
        for change in &self.changes {
            if change.tick.0 > tick.0 {
                break;
            }
            let delta = change
                .tick
                .0
                .checked_sub(previous_tick)
                .ok_or(TimingError::Overflow)?;
            numerator = numerator
                .checked_add(
                    u128::from(delta)
                        .checked_mul(u128::from(tempo))
                        .ok_or(TimingError::Overflow)?,
                )
                .ok_or(TimingError::Overflow)?;
            previous_tick = change.tick.0;
            tempo = change.microseconds_per_quarter;
        }
        let delta = tick
            .0
            .checked_sub(previous_tick)
            .ok_or(TimingError::Overflow)?;
        numerator = numerator
            .checked_add(
                u128::from(delta)
                    .checked_mul(u128::from(tempo))
                    .ok_or(TimingError::Overflow)?,
            )
            .ok_or(TimingError::Overflow)?;
        let denominator = u128::from(self.ppqn) * 1_000_000;
        let samples = numerator
            .checked_mul(u128::from(self.sample_rate))
            .ok_or(TimingError::Overflow)?;
        let rounded = samples
            .checked_add(denominator / 2)
            .ok_or(TimingError::Overflow)?
            / denominator;
        u64::try_from(rounded)
            .map(Sample)
            .map_err(|_| TimingError::Overflow)
    }
    pub fn tick_to_samples(&self, tick: Tick) -> Result<Sample, TimingError> {
        self.ticks_to_samples(tick)
    }
    pub fn samples_to_ticks(&self, sample: Sample) -> Result<Tick, TimingError> {
        if sample.0 == 0 {
            return Ok(Tick(0));
        }
        let mut high = 1u64;
        while self.ticks_to_samples(Tick(high))?.0 < sample.0 {
            high = high.checked_mul(2).ok_or(TimingError::Overflow)?;
        }
        let mut low = 0u64;
        while low < high {
            let mid = low + (high - low).div_ceil(2);
            if self.ticks_to_samples(Tick(mid))?.0 <= sample.0 {
                low = mid;
            } else {
                high = mid - 1;
            }
        }
        Ok(Tick(low))
    }
    pub fn sample_to_ticks(&self, sample: Sample) -> Result<Tick, TimingError> {
        self.samples_to_ticks(sample)
    }
}

impl MidiEvent {
    pub fn sample_position(&self, tempo: &TempoMap) -> Result<Sample, TimingError> {
        tempo.ticks_to_samples(self.tick)
    }
    pub fn musical_position(&self, meter: &MeterMap) -> crate::MusicalPosition {
        meter.position_at(self.tick)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeterChange {
    pub tick: Tick,
    pub numerator: u8,
    pub denominator: u8,
}
impl MeterChange {
    pub fn new(tick: Tick, numerator: u8, denominator: u8) -> Result<Self, TimingError> {
        if numerator == 0 || denominator == 0 || !denominator.is_power_of_two() {
            return Err(TimingError::Overflow);
        }
        Ok(Self {
            tick,
            numerator,
            denominator,
        })
    }
}

#[derive(Debug, Clone)]
pub struct MeterMap {
    ppqn: u16,
    changes: Vec<MeterChange>,
}
impl MeterMap {
    pub fn new(ppqn: u16, mut changes: Vec<MeterChange>) -> Result<Self, TimingError> {
        if ppqn == 0 {
            return Err(TimingError::InvalidPpqn);
        }
        changes.sort_by_key(|change| change.tick);
        if changes
            .first()
            .map(|change| change.tick.0 != 0)
            .unwrap_or(true)
        {
            changes.insert(
                0,
                MeterChange {
                    tick: Tick(0),
                    numerator: 4,
                    denominator: 4,
                },
            );
        }
        Ok(Self { ppqn, changes })
    }
    pub fn position_at(&self, tick: Tick) -> crate::MusicalPosition {
        let mut bar = 1u32;
        let mut segment_start = 0u64;
        let mut current = self.changes[0];
        for change in self.changes.iter().skip(1) {
            if change.tick.0 > tick.0 {
                break;
            }
            let bars = bars_between(segment_start, change.tick.0, self.ppqn, current);
            bar = bar.saturating_add(bars as u32);
            segment_start = change.tick.0;
            current = *change;
        }
        let beat_ticks = beat_ticks(self.ppqn, current.denominator);
        let bar_ticks = beat_ticks.saturating_mul(u64::from(current.numerator));
        let local = tick.0.saturating_sub(segment_start);
        let bar_offset = local.checked_div(bar_ticks).unwrap_or(0);
        let in_bar = if bar_ticks == 0 { 0 } else { local % bar_ticks };
        crate::MusicalPosition {
            bar: bar.saturating_add(bar_offset as u32),
            beat: (in_bar / beat_ticks.max(1)) as u32 + 1,
            tick: (in_bar % beat_ticks.max(1)) as u32,
        }
    }
    pub fn tick_to_position(&self, tick: Tick) -> crate::MusicalPosition {
        self.position_at(tick)
    }
    pub fn tick_at(&self, position: crate::MusicalPosition) -> Option<Tick> {
        if position.bar == 0 || position.beat == 0 {
            return None;
        }
        let mut segment_start = 0u64;
        let mut segment_bar = 1u32;
        let mut current = self.changes.first().copied()?;
        for change in self.changes.iter().skip(1) {
            let bars = bars_between(segment_start, change.tick.0, self.ppqn, current) as u32;
            let next_segment_bar = segment_bar.saturating_add(bars);
            if position.bar < next_segment_bar {
                return tick_in_segment(position, segment_start, segment_bar, current, self.ppqn);
            }
            segment_start = change.tick.0;
            segment_bar = next_segment_bar;
            current = *change;
        }
        tick_in_segment(position, segment_start, segment_bar, current, self.ppqn)
    }
}
fn tick_in_segment(
    position: crate::MusicalPosition,
    segment_start: u64,
    segment_bar: u32,
    meter: MeterChange,
    ppqn: u16,
) -> Option<Tick> {
    if position.bar < segment_bar || position.beat > u32::from(meter.numerator) {
        return None;
    }
    let beat_ticks = beat_ticks(ppqn, meter.denominator);
    if u64::from(position.tick) >= beat_ticks {
        return None;
    }
    let bar_ticks = beat_ticks.checked_mul(u64::from(meter.numerator))?;
    let offset = u64::from(position.bar - segment_bar)
        .checked_mul(bar_ticks)?
        .checked_add(u64::from(position.beat - 1).checked_mul(beat_ticks)?)?
        .checked_add(u64::from(position.tick))?;
    Some(Tick(segment_start.checked_add(offset)?))
}
fn beat_ticks(ppqn: u16, denominator: u8) -> u64 {
    u64::from(ppqn).saturating_mul(4) / u64::from(denominator)
}
fn bars_between(start: u64, end: u64, ppqn: u16, meter: MeterChange) -> u64 {
    let length = beat_ticks(ppqn, meter.denominator).saturating_mul(u64::from(meter.numerator));
    end.saturating_sub(start).checked_div(length).unwrap_or(0)
}
