//! Text on the firmware's console that can't fail. `uefi::println!`
//! panics when a write reports an error, and on a 2019 AMI desktop every
//! console write did once Chasm had the screen: the machine powered off
//! before the menu. Here each piece is written and its error ignored.

use core::fmt::{self, Write};

use uefi::proto::console::text::Output;
use uefi::system;

/// Writes to the console, ignoring errors piece by piece, so one rejected
/// write doesn't drop the rest of the line.
pub struct Lenient<'a>(pub &'a mut Output);

impl Write for Lenient<'_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let _ = self.0.write_str(s);
        Ok(())
    }
}

/// `args` and a line break on the console.
pub fn print_line(args: fmt::Arguments) {
    system::with_stdout(|out| {
        let mut out = Lenient(out);
        let _ = out.write_fmt(args);
        let _ = out.write_str("\n");
    });
}

/// `println!` that never panics: see [`print_line`].
macro_rules! println {
    ($($arg:tt)*) => {
        $crate::console::print_line(format_args!($($arg)*))
    };
}
pub(crate) use println;
