//! Which device the client whose call is answered now is on (`CurrentClient`, packages/runtime/src/store/instance/
//! clientContext.ts): what follows from its press, a lead told of it, names that device in its receipt, as the press does.

use std::future::Future;

tokio::task_local! {
    static DEVICE: String;
}

/// Does `work`, all of it pressed on this device.
pub async fn over<F: Future>(device_id: String, work: F) -> F::Output {
    DEVICE.scope(device_id, work).await
}

/// The device pressed on, where what runs now follows from a press.
pub fn device() -> Option<String> {
    DEVICE.try_with(Clone::clone).ok()
}

/// The same `work`, pressed on the device the task asking for it now is: for what a press goes on with in the background.
pub fn carried<F: Future>(work: F) -> impl Future<Output = F::Output> {
    let pressed = device();
    async move {
        match pressed {
            Some(device_id) => over(device_id, work).await,
            None => work.await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[expect(clippy::disallowed_methods, reason = "what goes on in the background")]
    async fn what_a_press_goes_on_with_in_the_background_is_from_its_device() {
        assert_eq!(device(), None);
        let started = over("dev_phone".to_owned(), async {
            let on = tokio::spawn(carried(async { device() }));
            let off = tokio::spawn(async { device() });
            (on.await.unwrap(), off.await.unwrap())
        });
        assert_eq!(started.await, (Some("dev_phone".to_owned()), None));
        assert_eq!(carried(async { device() }).await, None);
    }
}
