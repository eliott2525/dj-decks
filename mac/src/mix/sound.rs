//! The outputs of the Mac, through CoreAudio. The C side is in `native/sound.c`.
use super::output::{Card, Device, Opened, Outputs};
use super::rig::Stage;
use deck_live::Nanos;
use std::sync::Arc;

pub fn now() -> Nanos {
    0
}

pub struct System;

impl Outputs for System {
    fn now(&self) -> Nanos {
        now()
    }

    fn devices(&self) -> Vec<Device> {
        Vec::new()
    }

    fn open(&self, _: Option<&str>, _: &Arc<Stage>) -> Result<(Opened, Box<dyn Card>), String> {
        Err("The sound of the Mac isn't connected yet.".into())
    }
}
