use crate::avatar::Avatar;
use crate::cell::Cell;
use crate::decoder::Decoder;
use crate::grid::Grid;
use crate::reward::RewardChannel;
use crate::rules::{StepResult, step};
use crate::signal::SignalGrid;
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};
use std::collections::HashMap;

pub struct Simulation {
    current: Grid,
    next: Grid,
    signals: SignalGrid,
    next_signals: SignalGrid,
    rewards: RewardChannel,
    decoder: Decoder,
    generation: u64,
    rng: StdRng,
    last_result: StepResult,
    avatar: Avatar,
    transcripts: HashMap<(usize, usize), Vec<(String, String)>>,
}

impl Simulation {
    pub fn new(width: usize, height: usize) -> Self {
        let current = Grid::new(width, height);
        let next = Grid::new(width, height);
        let signals = SignalGrid::new(width, height);
        let next_signals = SignalGrid::new(width, height);
        let avatar = Avatar::new(width / 2, height / 2);
        Self {
            current,
            next,
            signals,
            next_signals,
            rewards: RewardChannel::default(),
            decoder: Decoder::default(),
            generation: 0,
            rng: StdRng::from_rng(&mut rand::rng()),
            last_result: StepResult {
                births: 0,
                deaths: 0,
                emissions: 0,
                rewarded: 0,
            },
            avatar,
            transcripts: HashMap::new(),
        }
    }

    /// Seed the RNG deterministically and randomize the grid at `density`.
    /// Same seed + density ⇒ same starting colony, so runs are reproducible.
    pub fn with_seed(mut self, seed: u64, density: f64) -> Self {
        self.rng = StdRng::seed_from_u64(seed);
        self.current.randomize(density, &mut self.rng);
        self.name_live_cells();
        self
    }

    pub fn avatar(&self) -> &Avatar {
        &self.avatar
    }

    pub fn move_avatar(&mut self, dx: i32, dy: i32) {
        self.avatar
            .move_by(dx, dy, self.current.width(), self.current.height());
    }

    pub fn query_cell(&self, x: usize, y: usize) -> Option<Cell> {
        let (w, h) = self.current.size();
        if x >= w || y >= h {
            return None;
        }
        let cell = self.current.get(x, y);
        if cell.is_alive() { Some(cell) } else { None }
    }

    pub fn cell_transcript(&self, x: usize, y: usize) -> &[(String, String)] {
        self.transcripts.get(&(x, y)).map_or(&[], |v| v.as_slice())
    }

    pub fn record_exchange(&mut self, x: usize, y: usize, player: String, cell: String) {
        self.transcripts
            .entry((x, y))
            .or_default()
            .push((player, cell));
    }

    fn name_live_cells(&mut self) {
        let mut positions = Vec::new();
        for (x, y, cell) in self.current.iter() {
            if cell.is_alive() && cell.name.iter().all(|b| *b == 0) {
                positions.push((x, y));
            }
        }
        let mut names = Vec::with_capacity(positions.len());
        for _ in 0..positions.len() {
            names.push(self.random_name());
        }
        for ((x, y), name) in positions.into_iter().zip(names) {
            if let Some(cell) = self.current.get_mut(x, y) {
                cell.name = name;
            }
        }
    }

    fn random_name(&mut self) -> [u8; 4] {
        let consonants = b"bcdfghjklmnpqrstvwxz";
        let vowels = b"aeiouy";
        let mut name = [0u8; 4];
        for (i, slot) in name.iter_mut().enumerate() {
            *slot = if i % 2 == 0 {
                consonants[self.rng.random_range(0..consonants.len())]
            } else {
                vowels[self.rng.random_range(0..vowels.len())]
            };
        }
        name
    }

    pub fn grid(&self) -> &Grid {
        &self.current
    }

    pub fn signals(&self) -> &SignalGrid {
        &self.signals
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn tick(&mut self) {
        let reward_signal = self.rewards.take();
        let result = step(
            &self.current,
            &mut self.next,
            &self.signals,
            &mut self.next_signals,
            reward_signal,
            &mut self.rng,
        );
        std::mem::swap(&mut self.current, &mut self.next);
        std::mem::swap(&mut self.signals, &mut self.next_signals);
        self.generation += 1;
        self.last_result = result;

        if let Some(sig) = reward_signal {
            self.decoder.push_signal(sig);
        } else if self.generation.is_multiple_of(10) {
            let dominant = self.dominant_signal_type();
            self.decoder.push_signal(dominant);
        }
    }

    pub fn reward(&mut self, signal_type: u8) {
        self.rewards.trigger(signal_type);
    }

    pub fn message(&self) -> String {
        self.decoder.message()
    }

    pub fn poke(&mut self, x: usize, y: usize) {
        let w = self.current.width();
        let h = self.current.height();
        if x >= w || y >= h {
            return;
        }
        let mut cell = self.current.get(x, y);
        if cell.is_alive() {
            cell.absorb(80);
            cell.soothe();
            cell.agitation = 0;
            cell.violence = 0;
            self.signals.add(x, y, 64);
        } else {
            let name = self.random_name();
            cell = Cell::alive(crate::cell::Genome::WILD);
            cell.energy = 120;
            cell.name = name;
            self.signals.add(x, y, 96);
        }
        self.current.set(x, y, cell);
    }

    pub fn dominant_state(&self) -> (crate::cell::CellState, usize) {
        let mut counts = [0usize; 6];
        for (_, _, cell) in self.current.iter() {
            if cell.is_alive() {
                counts[cell.state as usize] += 1;
            }
        }
        let mut best = crate::cell::CellState::Calm;
        let mut best_count = counts[best as usize];
        for (idx, count) in counts.iter().enumerate() {
            if *count > best_count {
                best_count = *count;
                best = match idx {
                    0 => crate::cell::CellState::Calm,
                    1 => crate::cell::CellState::Anxious,
                    2 => crate::cell::CellState::Angry,
                    3 => crate::cell::CellState::Sleepy,
                    4 => crate::cell::CellState::Passion,
                    5 => crate::cell::CellState::Quietude,
                    _ => crate::cell::CellState::Calm,
                };
            }
        }
        (best, best_count)
    }

    pub fn attachment_summary(&self) -> crate::cell::Attachment {
        // Accumulate in i32: i8 saturating_add would cap the sum at 127, and
        // `count as i8` would wrap above 127 live cells (128 -> -128).
        let mut total = [0i32; 5];
        let mut count = 0usize;
        for (_, _, cell) in self.current.iter() {
            if cell.is_alive() {
                total[0] += i32::from(cell.attachment.to_budding);
                total[1] += i32::from(cell.attachment.to_emitting);
                total[2] += i32::from(cell.attachment.to_resting);
                total[3] += i32::from(cell.attachment.to_crowds);
                total[4] += i32::from(cell.attachment.to_solitude);
                count += 1;
            }
        }
        if count > 0 {
            let n = count as i32;
            let avg = |v: i32| (v / n).clamp(i8::MIN as i32, i8::MAX as i32) as i8;
            return crate::cell::Attachment {
                to_budding: avg(total[0]),
                to_emitting: avg(total[1]),
                to_resting: avg(total[2]),
                to_crowds: avg(total[3]),
                to_solitude: avg(total[4]),
            };
        }
        crate::cell::Attachment::new()
    }

    pub fn reset(&mut self, density: f64) {
        self.current.randomize(density, &mut self.rng);
        self.name_live_cells();
        self.signals.clear();
        self.next_signals.clear();
        self.rewards = RewardChannel::default();
        self.decoder.clear();
        self.generation = 0;
        self.last_result = StepResult {
            births: 0,
            deaths: 0,
            emissions: 0,
            rewarded: 0,
        };
        self.avatar = Avatar::new(self.current.width() / 2, self.current.height() / 2);
        self.transcripts.clear();
    }

    pub fn population(&self) -> usize {
        self.current.live_cells()
    }

    pub fn average_energy(&self) -> f64 {
        let mut total = 0u64;
        let mut count = 0usize;
        for (_, _, cell) in self.current.iter() {
            if cell.is_alive() {
                total += u64::from(cell.energy);
                count += 1;
            }
        }
        if count == 0 {
            return 0.0;
        }
        (total as f64 / count as f64) / f64::from(Cell::MAX_ENERGY) * 100.0
    }

    pub fn genome_diversity(&self) -> usize {
        let mut seen = [false; 256];
        let mut distinct = 0;
        for (_, _, cell) in self.current.iter() {
            if cell.is_alive() {
                let idx = cell.genome.0 as usize;
                if !seen[idx] {
                    seen[idx] = true;
                    distinct += 1;
                }
            }
        }
        distinct
    }

    pub fn signal_stats(&self) -> (f64, u8) {
        (self.signals.average(), self.signals.max())
    }

    pub fn step_stats(&self) -> &StepResult {
        &self.last_result
    }

    pub fn reward_progress(&self) -> (Option<u8>, f64) {
        self.rewards.progress()
    }

    pub fn dominant_signal_type(&self) -> u8 {
        let mut counts = [0usize; 16];
        for (_, _, cell) in self.current.iter() {
            if cell.is_alive() {
                counts[cell.genome.signal_type() as usize] += 1;
            }
        }
        counts
            .iter()
            .enumerate()
            .max_by_key(|(_, c)| *c)
            .map(|(i, _)| i as u8)
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn with_seed_is_deterministic() {
        let a = Simulation::new(20, 10).with_seed(42, 0.5);
        let b = Simulation::new(20, 10).with_seed(42, 0.5);
        assert_eq!(a.population(), b.population());
        for (x, y, ca) in a.grid().iter() {
            let cb = b.grid().get(x, y);
            assert_eq!(ca.is_alive(), cb.is_alive(), "mismatch at ({x},{y})");
            assert_eq!(ca.name, cb.name, "name mismatch at ({x},{y})");
        }
    }

    #[test]
    fn attachment_summary_survives_large_populations() {
        // 200 live cells: `count as i8` would wrap to -56 in the old code.
        let mut sim = Simulation::new(20, 10);
        for y in 0..10 {
            for x in 0..20 {
                sim.poke(x, y);
                if let Some(cell) = sim.current.get_mut(x, y) {
                    cell.attachment.to_budding = 3;
                }
            }
        }
        assert_eq!(sim.population(), 200);
        let summary = sim.attachment_summary();
        // 200 cells * 3 / 200 = 3; the old i8 wrap gave 3 / -56 -> sign flip.
        assert_eq!(summary.to_budding, 3, "average wrong: {summary:?}");
    }

    #[test]
    fn poke_names_dead_cells() {
        let mut sim = Simulation::new(4, 4);
        sim.poke(1, 1);
        let cell = sim.query_cell(1, 1).expect("poked cell alive");
        assert!(!cell.name.iter().all(|b| *b == 0), "poked cell has no name");
    }
}
