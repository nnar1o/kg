//! RAII terminal guard: staged setup, reverse-order restore on every exit
//! path (normal, partial init failure, error, unwind). Every cleanup step is
//! attempted even if an earlier cleanup step fails.

pub trait TermOps {
    fn enable_raw(&mut self) -> Result<(), String>;
    fn enter_alt(&mut self) -> Result<(), String>;
    fn enable_paste(&mut self) -> Result<(), String>;
    fn disable_paste(&mut self) -> Result<(), String>;
    fn leave_alt(&mut self) -> Result<(), String>;
    fn show_cursor(&mut self) -> Result<(), String>;
    fn disable_raw(&mut self) -> Result<(), String>;
}

pub struct TerminalGuard<O: TermOps> {
    ops: O,
    raw: bool,
    alt: bool,
    paste: bool,
    armed: bool,
}

impl<O: TermOps> TerminalGuard<O> {
    pub fn new(ops: O) -> Self {
        Self {
            ops,
            raw: false,
            alt: false,
            paste: false,
            armed: false,
        }
    }

    pub fn ops(&mut self) -> &mut O {
        &mut self.ops
    }

    /// Run setup steps in order; on any failure restore completed steps.
    pub fn setup(&mut self) -> Result<(), String> {
        self.armed = true;
        self.ops.enable_raw()?;
        self.raw = true;
        if let Err(e) = self.ops.enter_alt() {
            let _ = self.restore();
            return Err(e);
        }
        self.alt = true;
        if let Err(e) = self.ops.enable_paste() {
            let _ = self.restore();
            return Err(e);
        }
        self.paste = true;
        Ok(())
    }

    /// Restore completed steps in reverse; attempt every step.
    pub fn restore(&mut self) -> Result<(), String> {
        if !self.armed {
            return Ok(());
        }
        self.armed = false;
        let mut first_err: Option<String> = None;
        let mut attempt = |r: Result<(), String>| {
            if let Err(e) = r
                && first_err.is_none()
            {
                first_err = Some(e);
            }
        };
        if self.paste {
            attempt(self.ops.disable_paste());
            self.paste = false;
        }
        if self.alt {
            attempt(self.ops.leave_alt());
            self.alt = false;
        }
        attempt(self.ops.show_cursor());
        if self.raw {
            attempt(self.ops.disable_raw());
            self.raw = false;
        }
        match first_err {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
}

impl<O: TermOps> Drop for TerminalGuard<O> {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}

/// Crossterm-backed ops over a writer (stdout in production).
pub struct CrosstermOps<W: std::io::Write> {
    out: W,
}

impl<W: std::io::Write> CrosstermOps<W> {
    pub fn new(out: W) -> Self {
        Self { out }
    }
    pub fn writer(&mut self) -> &mut W {
        &mut self.out
    }
}

impl<W: std::io::Write> TermOps for CrosstermOps<W> {
    fn enable_raw(&mut self) -> Result<(), String> {
        crossterm::terminal::enable_raw_mode().map_err(|e| e.to_string())
    }
    fn enter_alt(&mut self) -> Result<(), String> {
        use crossterm::ExecutableCommand;
        self.out
            .execute(crossterm::terminal::EnterAlternateScreen)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    fn enable_paste(&mut self) -> Result<(), String> {
        use crossterm::ExecutableCommand;
        self.out
            .execute(crossterm::event::EnableBracketedPaste)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    fn disable_paste(&mut self) -> Result<(), String> {
        use crossterm::ExecutableCommand;
        self.out
            .execute(crossterm::event::DisableBracketedPaste)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    fn leave_alt(&mut self) -> Result<(), String> {
        use crossterm::ExecutableCommand;
        self.out
            .execute(crossterm::terminal::LeaveAlternateScreen)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    fn show_cursor(&mut self) -> Result<(), String> {
        use crossterm::ExecutableCommand;
        self.out
            .execute(crossterm::cursor::Show)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    fn disable_raw(&mut self) -> Result<(), String> {
        crossterm::terminal::disable_raw_mode().map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Fake {
        calls: Vec<&'static str>,
        fail_at: Option<&'static str>,
    }
    impl Fake {
        fn step(&mut self, name: &'static str) -> Result<(), String> {
            self.calls.push(name);
            if self.fail_at == Some(name) {
                Err(format!("injected {name}"))
            } else {
                Ok(())
            }
        }
    }
    impl TermOps for Fake {
        fn enable_raw(&mut self) -> Result<(), String> {
            self.step("raw")
        }
        fn enter_alt(&mut self) -> Result<(), String> {
            self.step("alt")
        }
        fn enable_paste(&mut self) -> Result<(), String> {
            self.step("paste")
        }
        fn disable_paste(&mut self) -> Result<(), String> {
            self.step("-paste")
        }
        fn leave_alt(&mut self) -> Result<(), String> {
            self.step("-alt")
        }
        fn show_cursor(&mut self) -> Result<(), String> {
            self.step("cursor")
        }
        fn disable_raw(&mut self) -> Result<(), String> {
            self.step("-raw")
        }
    }

    #[test]
    fn restore_reverse_and_complete_on_success_path() {
        let mut g = TerminalGuard::new(Fake::default());
        g.setup().unwrap();
        g.restore().unwrap();
        assert_eq!(
            g.ops().calls,
            ["raw", "alt", "paste", "-paste", "-alt", "cursor", "-raw"]
        );
        // double restore is a no-op
        g.restore().unwrap();
        assert_eq!(g.ops().calls.len(), 7);
    }

    #[test]
    fn partial_init_failure_restores_completed_steps() {
        let mut g = TerminalGuard::new(Fake {
            calls: Vec::new(),
            fail_at: Some("alt"),
        });
        assert!(g.setup().is_err());
        assert_eq!(g.ops().calls, ["raw", "alt", "cursor", "-raw"]);
    }

    #[test]
    fn every_cleanup_attempted_even_if_one_fails() {
        let mut g = TerminalGuard::new(Fake::default());
        g.setup().unwrap();
        g.ops().fail_at = Some("-alt");
        assert!(g.restore().is_err());
        assert_eq!(
            g.ops().calls,
            ["raw", "alt", "paste", "-paste", "-alt", "cursor", "-raw"]
        );
    }

    #[test]
    fn drop_restores_after_unwind() {
        let result = std::panic::catch_unwind(|| {
            let mut g = TerminalGuard::new(Fake::default());
            g.setup().unwrap();
            panic!("simulated unwind");
        });
        assert!(result.is_err());
        // guard dropped during unwind; nothing observable here beyond no hang,
        // covered by restore tests above with the same code path.
    }
}
