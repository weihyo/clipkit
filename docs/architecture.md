# How clipkit reads and publishes a selection

A single copy can offer plain text, HTML and an image. Looking up the current clipboard separately for each format can combine data from two different copies. Comparing format lists also misses changes: two successive screenshots can both offer only PNG. These two cases explain why clipkit ties a read to one source and watches native changes rather than comparing payloads.

The [public API](../src/lib.rs) is synchronous. The private [driver](../src/backend.rs) owns native resources and translates platform outcomes into common read and write results. Applications choose the calling thread, decide what to keep and handle persistence or paste. See the [README](../README.md#getting-started) for examples and feature selection.

## One source per read

Both a direct read and a [change event](../src/watch.rs) use the same [read sequence](../src/access.rs):

1. Begin access to the source and enumerate its native formats. This does not fetch every payload.
2. Lend the callback a view of that source. Fetch representations on demand against one shared byte budget. Missing, present but empty, and unreadable data have different results.
3. Finish access before returning the callback result. If the driver detects a source change at this point, even a successful callback result is discarded.

Return owned data from the callback. Save it or notify another thread only after the **outer read succeeds**. The driver cannot undo side effects inside the callback. Keep the callback short: on Windows it holds the clipboard open.

An application that needs an image fallback must collect the alternatives during that same read. Fetching more formats costs transfer bytes, but reopening the clipboard after a decoder fails could yield a different image. Decode after releasing the source. A decoder can try another representation for invalid or unsupported data, but not to bypass a resource limit. The encoded transfer budget and decoded pixel limit protect against different costs.

## What holds the source together

| Driver | Read and change detection | Publication |
| --- | --- | --- |
| [macOS](../src/backend/macos.rs) | Poll the pasteboard change count and check it again when access ends. Polling can miss intervening changes. | Prepare objects before clearing the board. For files, check the resulting file URLs against the requested paths. |
| [Windows](../src/backend/windows.rs) | Open the clipboard once for the read. Delayed rendering can advance the sequence number under the lock, so that change alone does not invalidate the read. | Use an owner window, clear once and [check each format](../src/backend/windows_batch.rs). A later failure cannot restore the old contents. |
| [X11](../src/backend/linux/x11.rs) | Check the selection owner and observe timestamps and XFixes notifications. An owner that silently replaces bytes without announcing a selection can evade detection. | Keep the owner alive to answer later requests, including [incremental transfers](../src/backend/incr.rs). Dropping the owner can make data unavailable. |
| [Wayland](../src/backend/linux/wayland.rs) | Read the offer delivered with the event, even when the MIME list matches the previous one. | Offer the batch on the selected seat. A successful offer cannot guarantee delivery to a future reader. |

On Linux, [detection](../src/backend/linux.rs) prefers a named seat with regular data-control support when the Wayland feature is enabled. Otherwise it tries X11. Pass clones of one detected backend to the watcher and clipboard so they agree on the display protocol and seat. This shares a choice, not a live read or a lock. A Linux transfer has a deadline; receiving another chunk does not restart it. The deadline does not cover arbitrary application code or a future paste request.

## Publication and retry

A [batch](../src/batch.rs) groups representations of one copy. It does not make native publication atomic. Prepare and validate the batch before replacing the clipboard. For work queued by the application, `write_if` checks whether the request is still current before submission. Cancellation after submission cannot roll back the write.

| Result | What the caller knows | Consequence |
| --- | --- | --- |
| `NotWritten` | This operation did not modify the clipboard. | Inspect the reason. A rejected combination may justify a simpler batch if the request is still current. Do not resubmit a cancelled request. |
| `Partial` | Publication failed after modification began. Even the first format can fail after clearing. | Do not retry automatically or assume a usable subset remains. |
| `Unknown` | The driver cannot establish the final state. | Do not retry automatically. A second write could overwrite a newer copy. |
| Success | The backend accepted the data or took ownership. | Treat target application delivery as a separate outcome. |

For cached images, validation can retain the original PNG bytes instead of encoding them again. A caller that raises the encoded size limit for a known local file must also bound the file read. This does not relax external read limits or pixel validation. See [image options and limits](../README.md#features-and-platform-limits).

## Watcher lifetime and verification

The caller runs the watcher and controls its lifetime. The initial selection is skipped by default. A clear is a separate event, not empty text. Self-writes can be observed; history deduplication and sensitivity policy belong to the application. A sensitivity marker is a hint, not access control.

The shutdown handle wakes native event waits and Linux data waits. It cannot interrupt a callback. Wait for `run` to return before treating shutdown as complete. No watcher can recover every selection the system has already overwritten.

The [access tests](../src/access.rs) simulate a source changing at the final check. The [public API tests](../tests/api.rs) cover cancellation before startup and invalid input without touching a desktop.

[CI](../.github/workflows/ci.yml) runs the [Linux feature tests](../scripts/ci.sh) even when a documentation PR omits the macOS and Windows jobs. Changes to a backend always run all three platforms. Neither plan proves ownership or delivery on a live desktop. For those checks, follow the [isolated native test instructions](../README.md#native-tests).
