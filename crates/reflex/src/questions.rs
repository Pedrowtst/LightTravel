// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Asks the quick model without standing still, so that the screen stays in sight.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

use lighttravel_judge::{Choice, Judge, Trouble};

use crate::{BLINK_S, Eye, Run};

const AT_ONCE: usize = 3; // questions that are still open

pub type Question = Arc<dyn Fn(&dyn Judge) -> Result<Choice, Trouble> + Send + Sync>;

pub struct Questions<'a> {
    judge: Arc<dyn Judge>,
    stop: &'a AtomicBool,
    end: f64,
    patience: f64,
    open: Arc<()>, // as many hold it as there are questions, and one more
}

impl<'a> Questions<'a> {
    /// A reply that takes longer than patience is probably lost, so the question is asked once more.
    pub fn new(judge: &Arc<dyn Judge>, stop: &'a AtomicBool, end: f64, patience: f64) -> Self {
        Questions { judge: judge.clone(), stop, end, patience, open: Arc::default() }
    }

    /// The answer. None when it is about the past, or when there was not one.
    ///
    /// A model that asks for a pause gets it. One that fails puts an end to the run.
    pub fn ask(
        &self,
        eye: &mut Eye,
        run: &mut Run,
        question: &Question,
        mut is_past: impl FnMut(&mut Eye, &Run) -> bool,
    ) -> Option<Choice> {
        let ((tell, replies), scene, asked) = (mpsc::channel(), eye.scene, eye.now());
        let send = |number: usize| {
            let (tell, judge, question, open) = (tell.clone(), self.judge.clone(), question.clone(), self.open.clone());
            scene.aside(Box::new(move || {
                let reply = question(&*judge);
                drop(open);
                let _ = tell.send((number, reply)); // nobody listens any more when it was about the past
            }));
        };
        let (mut tries, mut failed, mut first) = (0, 0, None);
        while failed == 0 || failed < tries {
            if tries == 0 && Arc::strong_count(&self.open) <= AT_ONCE {
                send(0);
                tries = 1;
            }
            match replies.try_recv() {
                Ok((_, Ok(choice))) => return Some(choice),
                Ok((number, Err(why))) => {
                    failed += 1;
                    first = if number == 0 { Some(why) } else { first.or(Some(why)) };
                }
                Err(_) if is_past(eye, run) => return None,
                Err(_) => {
                    if tries == 1 && eye.now() - asked > self.patience && Arc::strong_count(&self.open) <= AT_ONCE {
                        send(1);
                        tries = 2;
                    }
                    scene.sleep(BLINK_S);
                }
            }
        }
        match first? {
            Trouble::Busy(seconds) => {
                let began = eye.now();
                let end = began + seconds.min((self.end - began).max(0.0));
                while !self.stop.load(Ordering::Relaxed) && eye.now() < end {
                    scene.sleep((end - eye.now()).min(0.01));
                }
                run.paused += eye.now() - began;
            }
            Trouble::NoAnswer(why) => run.trouble = format!("{} did not answer ({why}).", self.judge.name()),
        }
        None
    }
}
