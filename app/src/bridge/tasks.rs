use super::*;

/// Where the event stream of this window stands ([`crate::stream`]): the number of its last event, then the state
/// of the core, which holds every event up to it.
#[tauri::command]
#[specta::specta]
pub async fn stream_state(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    streams: State<'_, crate::stream::Streams>,
) -> Result<crate::stream::StreamState, ErrorDto> {
    let seq = streams.last(window.label());
    blocking(&windows, &window, move |core| {
        Ok(crate::stream::StreamState {
            seq,
            tasks: core.tasks(),
        })
    })
    .await
}

/// Cancels a task.
#[tauri::command]
#[specta::specta]
pub async fn cancel_task(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    id: TaskIdDto,
) -> Result<(), ErrorDto> {
    blocking(&windows, &window, move |core| core.cancel_task(id.into())).await
}
