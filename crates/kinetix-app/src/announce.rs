/*
 * Copyright 2026 Julien Bombled
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

//! Short messages announcing what a board unlocked: only a few are on screen at once, the others
//! wait their turn.

use std::collections::VecDeque;

/// Messages waiting and on screen.
#[derive(Debug, Default)]
pub struct Announcements {
    waiting: VecDeque<String>,
    shown: Vec<(String, f32)>,
}

impl Announcements {
    /// Queues a message.
    pub fn push(&mut self, text: String) {
        self.waiting.push_back(text);
    }

    /// Ages the messages on screen by `dt` and brings waiting ones in, at most `max` at once,
    /// each for `life` seconds.
    pub fn update(&mut self, dt: f32, max: usize, life: f32) {
        for (_, left) in &mut self.shown {
            *left -= dt;
        }
        self.shown.retain(|(_, left)| *left > 0.0);
        while self.shown.len() < max {
            let Some(text) = self.waiting.pop_front() else {
                break;
            };
            self.shown.push((text, life));
        }
    }

    /// Messages on screen, oldest first, with the seconds each has left.
    pub fn visible(&self) -> impl Iterator<Item = (&str, f32)> {
        self.shown.iter().map(|(text, left)| (text.as_str(), *left))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_most_two_messages_show_and_the_rest_wait() {
        let mut queue = Announcements::default();
        for text in ["a", "b", "c"] {
            queue.push(text.to_owned());
        }
        queue.update(0.0, 2, 1.0);
        let names = |q: &Announcements| q.visible().map(|(t, _)| t.to_owned()).collect::<Vec<_>>();
        assert_eq!(names(&queue), ["a", "b"]);
        queue.update(1.5, 2, 1.0);
        assert_eq!(names(&queue), ["c"]);
        queue.update(1.5, 2, 1.0);
        assert!(names(&queue).is_empty());
    }
}
