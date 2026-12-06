# Read the viewer’s launch journal

## Read a launch

If a window started from Finder or the desktop fails to appear, look in the
per-user log folder. The viewer opens its journal before creating the event loop.
You can read the log files while the viewer runs. The command-line program,
viewer usage errors and `ferritecad-viewer --solver-info` do not create a journal.

| Platform | Default log folder |
| --- | --- |
| macOS | `~/Library/Logs/FerriteCAD` |
| Windows | `%LOCALAPPDATA%\FerriteCAD\Logs` |
| Linux | `$XDG_STATE_HOME/ferritecad/logs`, default `~/.local/state/ferritecad/logs` |

Set `FERRITECAD_LOG_DIR` to choose a different folder. A relative value is
resolved from the working directory. The viewer creates a missing folder, with
private folder and file permissions on Unix. A link or a file in place of the
folder is refused. If it cannot open the journal, or a write later fails, it
reports the problem once on standard error. You can continue using the window.

Find files with the same `viewer-<UTC start>-<pid>-<uuid>` prefix. The UUID
identifies a launch even if the OS reuses the PID. Read `.1.log` for startup and
the highest numbered `.log` for the latest records. Each header gives the segment
number, program version, platform, architecture, PID, instance and UTC start.
Within a segment, read the UTC time and kind:

| Kind | Meaning |
| --- | --- |
| `error` | An application diagnostic also printed on standard error. Error text may include a file path. |
| `panic` | A Rust panic location and message recorded when the hook can obtain the journal lock. |
| `exit` | The event loop returned, or the window failed with the reported error and its causes. |

The journal records neither user input nor model geometry. It does not capture
third-party stdout/stderr, nor send anything over the network. A missing exit record
cannot identify the cause of a crash. A loader failure before startup, native fault,
kill or abort may leave no final record. A power cut may lose recent writes.
Use [memory measurements](viewer-memory.md) to investigate memory use. To
retrieve a model after interruption, use [crash recovery](document-crash-recovery.md#recover-a-document).

## Rotation and cleanup

Each log line fits within 16 KiB including its newline. Control characters are
escaped (except tab), and a long message ends with `[truncated]`.
At 16 MiB the viewer rotates to a new segment. It keeps the first and current
segments, normally up to 32 MiB per instance. A failed rotation or removal can
leave a third segment and stop further logging.

At startup the viewer retains the four newest finished instances by their UUIDs.
It checks the instance's lock and the headers before removing recognised files.
Running instances, unknown files and links are left alone. Permissions or an
interrupted cleanup may leave more files on disk. The limit applies per launch.
The [session decision](decisions/0005-document-session.md) describes the separate
files that preserve accepted work. The [journal implementation](../crates/ferritecad-app/src/journal.rs)
defines the record and retention rules.
