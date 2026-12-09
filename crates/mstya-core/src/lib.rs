#![forbid(unsafe_code)]
//! Owned, engine-independent state. Mutate on one producer thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Boot,
    Loading,
    AwaitingSnapshot,
    Active,
    MainMenu,
    Suspended,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transition {
    BeginLoad,
    LoadSucceeded,
    LoadFailed,
    NewGame,
    MainMenu,
    Suspend,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vital {
    pub current: f32,
    pub maximum: f32,
}
impl Vital {
    pub fn fraction(self) -> Option<f32> {
        if !self.current.is_finite() || !self.maximum.is_finite() || self.maximum <= 0.0 {
            return None;
        }
        Some((self.current / self.maximum).clamp(0.0, 1.0))
    }
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vitals {
    pub health: Vital,
    pub magicka: Vital,
    pub stamina: Vital,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Snapshot {
    pub generation: u64,
    pub sequence: u64,
    pub vitals: Vitals,
    pub in_combat: bool,
    pub sneaking: bool,
    pub alive: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reject {
    WrongPhase,
    WrongGeneration,
    OutOfOrder,
    InvalidVitals,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionError {
    InvalidTransition,
    GenerationExhausted,
}
#[derive(Debug)]
pub struct StateStore {
    phase: Phase,
    generation: u64,
    latest: Option<Snapshot>,
}
impl Default for StateStore {
    fn default() -> Self {
        Self::new()
    }
}
impl StateStore {
    pub fn new() -> Self {
        Self {
            phase: Phase::Boot,
            generation: 0,
            latest: None,
        }
    }
    pub fn generation(&self) -> u64 {
        self.generation
    }
    pub fn phase(&self) -> Phase {
        self.phase
    }
    pub fn visible_snapshot(&self) -> Option<&Snapshot> {
        self.latest
            .as_ref()
            .filter(|s| self.phase == Phase::Active && s.alive)
    }
    pub fn transition(&mut self, event: Transition) -> Result<u64, TransitionError> {
        use {Phase as P, Transition as T};
        let next = match event {
            T::BeginLoad => P::Loading,
            T::LoadSucceeded if self.phase == P::Loading => P::AwaitingSnapshot,
            T::LoadFailed if self.phase == P::Loading => P::Suspended,
            T::NewGame => P::AwaitingSnapshot,
            T::MainMenu => P::MainMenu,
            T::Suspend => P::Suspended,
            _ => return Err(TransitionError::InvalidTransition),
        };
        let generation = self
            .generation
            .checked_add(1)
            .ok_or(TransitionError::GenerationExhausted)?;
        self.generation = generation;
        self.phase = next;
        self.latest = None;
        Ok(generation)
    }
    pub fn publish(&mut self, snapshot: Snapshot) -> Result<(), Reject> {
        if !matches!(self.phase, Phase::AwaitingSnapshot | Phase::Active) {
            return Err(Reject::WrongPhase);
        }
        if snapshot.generation != self.generation {
            return Err(Reject::WrongGeneration);
        }
        if self
            .latest
            .as_ref()
            .is_some_and(|s| snapshot.sequence <= s.sequence)
        {
            return Err(Reject::OutOfOrder);
        }
        let v = snapshot.vitals;
        if [v.health, v.magicka, v.stamina]
            .iter()
            .any(|v| v.fraction().is_none())
        {
            return Err(Reject::InvalidVitals);
        }
        self.latest = Some(snapshot);
        self.phase = Phase::Active;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn snapshot(generation: u64, sequence: u64) -> Snapshot {
        let v = Vital {
            current: 100.,
            maximum: 100.,
        };
        Snapshot {
            generation,
            sequence,
            vitals: Vitals {
                health: v,
                magicka: v,
                stamina: v,
            },
            in_combat: false,
            sneaking: false,
            alive: true,
        }
    }
    #[test]
    fn reload_discards_old_generation() {
        let mut s = StateStore::new();
        let g = s.transition(Transition::NewGame).unwrap();
        s.publish(snapshot(g, 1)).unwrap();
        assert!(s.visible_snapshot().is_some());
        s.transition(Transition::BeginLoad).unwrap();
        assert!(s.visible_snapshot().is_none());
        assert_eq!(s.publish(snapshot(g, 2)), Err(Reject::WrongPhase));
        let g2 = s.transition(Transition::LoadSucceeded).unwrap();
        assert_eq!(s.publish(snapshot(g, 3)), Err(Reject::WrongGeneration));
        assert!(s.visible_snapshot().is_none());
        s.publish(snapshot(g2, 1)).unwrap();
        assert!(s.visible_snapshot().is_some());
    }
    #[test]
    fn invalid_and_out_of_order() {
        let mut s = StateStore::new();
        let g = s.transition(Transition::NewGame).unwrap();
        let mut v = snapshot(g, 1);
        v.vitals.health.maximum = f32::NAN;
        assert_eq!(s.publish(v), Err(Reject::InvalidVitals));
        assert!(s.visible_snapshot().is_none());
        s.publish(snapshot(g, 2)).unwrap();
        assert_eq!(s.publish(snapshot(g, 2)), Err(Reject::OutOfOrder));
    }
    #[test]
    fn death_and_failure_hide() {
        let mut s = StateStore::new();
        let g = s.transition(Transition::NewGame).unwrap();
        let mut v = snapshot(g, 1);
        v.alive = false;
        s.publish(v).unwrap();
        assert!(s.visible_snapshot().is_none());
        s.transition(Transition::BeginLoad).unwrap();
        s.transition(Transition::LoadFailed).unwrap();
        assert_eq!(s.phase(), Phase::Suspended);
        assert!(s.visible_snapshot().is_none());
    }
    #[test]
    fn fractions_are_bounded() {
        assert_eq!(
            Vital {
                current: -1.,
                maximum: 100.
            }
            .fraction(),
            Some(0.)
        );
        assert_eq!(
            Vital {
                current: 200.,
                maximum: 100.
            }
            .fraction(),
            Some(1.)
        );
        assert_eq!(
            Vital {
                current: 1.,
                maximum: 0.
            }
            .fraction(),
            None
        );
    }
}
