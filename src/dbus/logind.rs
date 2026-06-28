use std::os::fd::OwnedFd;

use anyhow::{Context, Result};
use logind_zbus::manager::{
    InhibitType::{self, HandleLidSwitch},
    ManagerProxy,
};

use crate::state::Common;

pub fn inhibit_lid(common: &Common) -> Result<OwnedFd> {
    let fd = futures_executor::block_on(async {
        let conn = common.dbus_state.system_conn().await?;
        let manager = ManagerProxy::new(conn).await?;
        manager
            .inhibit(
                HandleLidSwitch,
                "cosmic-comp",
                "External output connected",
                "block",
            )
            .await
    })?;

    Ok(fd.into())
}

/// Acquire a delay-type sleep inhibitor lock from logind.
///
/// Holding this lock guarantees that logind will fire `PrepareForSleep(true)`
/// and wait (up to its configured `InhibitDelayMaxSec`, default 5s) before
/// actually suspending. Releasing it (drop) tells logind we are done preparing.
pub fn inhibit_sleep(common: &Common) -> Result<OwnedFd> {
    let fd = futures_executor::block_on(async {
        let conn = common.dbus_state.system_conn().await?;
        let manager = ManagerProxy::new(conn).await?;
        manager
            .inhibit(
                InhibitType::Sleep,
                "cosmic-comp",
                "Pausing rendering before suspend",
                "delay",
            )
            .await
    })?;

    Ok(fd.into())
}

pub fn lid_closed(common: &Common) -> Result<bool> {
    futures_executor::block_on(async {
        let conn = common.dbus_state.system_conn().await?;
        let manager = ManagerProxy::new(conn).await?;
        manager
            .lid_closed()
            .await
            .context("Failed to talk to logind")
    })
}
