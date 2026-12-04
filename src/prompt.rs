use anyhow::Result;
use std::io::{self, BufRead, IsTerminal, Write};

pub struct Prompt {
    input: Input,
}

enum Input {
    Terminal,
    NonInteractive,
    #[cfg(test)]
    Lines(Vec<String>),
}

impl Prompt {
    pub fn from_stdio() -> Self {
        let input = if io::stdin().is_terminal() {
            Input::Terminal
        } else {
            Input::NonInteractive
        };
        Prompt { input }
    }

    #[cfg(test)]
    pub fn non_interactive() -> Self {
        Prompt {
            input: Input::NonInteractive,
        }
    }

    #[cfg(test)]
    pub fn answering(answers: &[&str]) -> Self {
        Prompt {
            input: Input::Lines(answers.iter().rev().map(|s| (*s).to_owned()).collect()),
        }
    }

    pub fn is_interactive(&self) -> bool {
        !matches!(self.input, Input::NonInteractive)
    }

    pub fn confirm(&mut self, question: &str) -> Result<bool> {
        match &mut self.input {
            Input::NonInteractive => Ok(false),
            Input::Terminal => {
                print!("{question} [y/N] ");
                io::stdout().flush()?;
                let mut line = String::new();
                let read = io::stdin().lock().read_line(&mut line)?;
                if read == 0 {
                    return Ok(false);
                }
                Ok(is_yes(&line))
            }
            #[cfg(test)]
            Input::Lines(lines) => Ok(lines.pop().is_some_and(|line| is_yes(&line))),
        }
    }
}

fn is_yes(answer: &str) -> bool {
    matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}
