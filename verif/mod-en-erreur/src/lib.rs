//! A mod that fails on purpose at its tenth frame, for `verif-chargement`
//! only: never put it in the game's mods folder. The load test must show it
//! stopping alone, with its `stop` called, while the process lives on.

use commun::{Script, log};

struct Fails {
    frames: u32,
}

impl Script for Fails {
    fn tick(&mut self, _now: u64) {
        self.frames += 1;
        let values: Vec<u32> = Vec::new();
        if self.frames == 10 {
            // An index out of bounds: a panic, as a real bug would cause.
            log(&format!("valeur {}", values[self.frames as usize]));
        }
    }

    fn stop(&mut self) -> bool {
        log(&format!("stop appele apres {} images", self.frames));
        true
    }
}

extern "C" fn script_main() {
    commun::run(|| Fails { frames: 0 });
}

commun::plugin!("ModEnErreur", script_main);
