/// Generic undo/redo stack using the Command pattern.
///
/// Each command stores enough state to undo and redo itself.
/// The stack manages command history and the current position.

/// A command that can set a keypoint's position (or remove it by setting to None).
#[derive(Debug, Clone)]
pub struct MoveKeypointCommand {
    pub frame_idx: usize,
    pub kp_name: String,
    pub old_x: Option<f64>,
    pub old_y: Option<f64>,
    pub new_x: Option<f64>,
    pub new_y: Option<f64>,
}

/// Generic undo stack for keypoint move commands.
pub struct UndoStack {
    commands: Vec<MoveKeypointCommand>,
    /// Index pointing past the last executed command.
    /// undo pops from here, redo pushes forward.
    cursor: usize,
}

impl UndoStack {
    pub fn new() -> Self {
        Self {
            commands: Vec::new(),
            cursor: 0,
        }
    }

    /// Push a new command, executing its "redo" effect.
    /// Discards any commands after the current cursor (forked history).
    pub fn push(&mut self, cmd: MoveKeypointCommand) {
        self.commands.truncate(self.cursor);
        self.commands.push(cmd);
        self.cursor += 1;
    }

    /// Undo the last command. Returns the command to apply (caller applies the old values).
    pub fn undo(&mut self) -> Option<&MoveKeypointCommand> {
        if self.cursor == 0 {
            return None;
        }
        self.cursor -= 1;
        Some(&self.commands[self.cursor])
    }

    /// Redo the next command. Returns the command to apply (caller applies the new values).
    pub fn redo(&mut self) -> Option<&MoveKeypointCommand> {
        if self.cursor >= self.commands.len() {
            return None;
        }
        let cmd = &self.commands[self.cursor];
        self.cursor += 1;
        Some(cmd)
    }

    pub fn can_undo(&self) -> bool {
        self.cursor > 0
    }

    pub fn can_redo(&self) -> bool {
        self.cursor < self.commands.len()
    }

    pub fn clear(&mut self) {
        self.commands.clear();
        self.cursor = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_cmd(
        name: &str,
        old: (Option<f64>, Option<f64>),
        new: (Option<f64>, Option<f64>),
    ) -> MoveKeypointCommand {
        MoveKeypointCommand {
            frame_idx: 0,
            kp_name: name.to_string(),
            old_x: old.0,
            old_y: old.1,
            new_x: new.0,
            new_y: new.1,
        }
    }

    #[test]
    fn test_push_and_undo() {
        let mut stack = UndoStack::new();
        stack.push(make_cmd(
            "eye",
            (Some(10.0), Some(20.0)),
            (Some(30.0), Some(40.0)),
        ));

        assert!(stack.can_undo());
        let cmd = stack.undo().unwrap();
        assert_eq!(cmd.old_x, Some(10.0));
        assert_eq!(cmd.old_y, Some(20.0));
        assert!(!stack.can_undo());
    }

    #[test]
    fn test_undo_redo() {
        let mut stack = UndoStack::new();
        stack.push(make_cmd(
            "eye",
            (Some(10.0), Some(20.0)),
            (Some(30.0), Some(40.0)),
        ));

        stack.undo();
        assert!(stack.can_redo());

        let cmd = stack.redo().unwrap();
        assert_eq!(cmd.new_x, Some(30.0));
        assert!(!stack.can_redo());
    }

    #[test]
    fn test_push_after_undo_discards_redo() {
        let mut stack = UndoStack::new();
        stack.push(make_cmd(
            "eye",
            (Some(10.0), Some(20.0)),
            (Some(30.0), Some(40.0)),
        ));
        stack.push(make_cmd(
            "ear",
            (Some(50.0), Some(60.0)),
            (Some(70.0), Some(80.0)),
        ));

        stack.undo(); // undo ear move
        // Now push a new command, which should discard the ear move from redo
        stack.push(make_cmd(
            "c7",
            (Some(90.0), Some(100.0)),
            (Some(110.0), Some(120.0)),
        ));

        assert!(!stack.can_redo()); // ear move is gone
        assert!(stack.can_undo());

        let cmd = stack.undo().unwrap();
        assert_eq!(cmd.kp_name, "c7");
    }

    #[test]
    fn test_multiple_undos() {
        let mut stack = UndoStack::new();
        stack.push(make_cmd(
            "eye",
            (Some(1.0), Some(1.0)),
            (Some(2.0), Some(2.0)),
        ));
        stack.push(make_cmd(
            "ear",
            (Some(3.0), Some(3.0)),
            (Some(4.0), Some(4.0)),
        ));
        stack.push(make_cmd(
            "c7",
            (Some(5.0), Some(5.0)),
            (Some(6.0), Some(6.0)),
        ));

        let cmd3 = stack.undo().unwrap();
        assert_eq!(cmd3.kp_name, "c7");
        let cmd2 = stack.undo().unwrap();
        assert_eq!(cmd2.kp_name, "ear");
        let cmd1 = stack.undo().unwrap();
        assert_eq!(cmd1.kp_name, "eye");
        assert!(stack.undo().is_none());
    }

    #[test]
    fn test_undo_delete() {
        let mut stack = UndoStack::new();
        // Delete = move to None, None
        stack.push(make_cmd("eye", (Some(10.0), Some(20.0)), (None, None)));

        let cmd = stack.undo().unwrap();
        // Undo restores old position
        assert_eq!(cmd.old_x, Some(10.0));
        assert_eq!(cmd.old_y, Some(20.0));
    }
}
