// Licensed under the Apache-2.0 license

//! Configurable-capacity TDISP responder state.

use core::cell::Cell;

use caliptra_mcu_spdm_codec::vendor_defined::pci_sig::tdisp::{
    InterfaceId, TdiStatus, START_INTERFACE_NONCE_SIZE,
};

/// Default maximum number of TDISP interfaces tracked by [`super::TdispResponder::new`].
pub const MAX_TDISP_INTERFACES: usize = 64;

/// Single TDISP interface-state slot for caller-sized responder storage.
pub struct TdispSlot(Cell<Option<TdispInterfaceState>>);

impl TdispSlot {
    /// Creates an empty interface-state slot.
    pub const fn new() -> Self {
        Self(Cell::new(None))
    }

    /// Creates an array of `N` empty interface-state slots.
    pub const fn array<const N: usize>() -> [Self; N] {
        [const { Self::new() }; N]
    }
}

impl Default for TdispSlot {
    fn default() -> Self {
        Self::new()
    }
}

pub(crate) struct TdispState<S = [TdispSlot; MAX_TDISP_INTERFACES]> {
    interfaces: S,
}

impl TdispState<[TdispSlot; MAX_TDISP_INTERFACES]> {
    pub(crate) const fn new() -> Self {
        Self {
            interfaces: TdispSlot::array(),
        }
    }
}

impl<S> TdispState<S>
where
    S: AsRef<[TdispSlot]>,
{
    pub(crate) fn with_storage(mut interfaces: S) -> Option<Self>
    where
        S: AsMut<[TdispSlot]>,
    {
        let slice = interfaces.as_mut();
        if slice.is_empty() {
            return None;
        }
        for slot in slice {
            slot.0.set(None);
        }
        Some(Self { interfaces })
    }

    pub(crate) fn capacity(&self) -> usize {
        self.interfaces.as_ref().len()
    }

    pub(crate) fn interface_state(&self, interface_id: InterfaceId) -> Option<TdispInterfaceState> {
        self.slot(interface_id).and_then(|slot| slot.0.get())
    }

    fn slot(&self, interface_id: InterfaceId) -> Option<&TdispSlot> {
        self.interfaces
            .as_ref()
            .iter()
            .find(|slot| matches!(slot.0.get(), Some(state) if state.interface_id == interface_id))
    }

    /// Applies `f` to the state of a tracked interface. Returns `false` if the
    /// interface is not tracked.
    fn update(&self, interface_id: InterfaceId, f: impl FnOnce(&mut TdispInterfaceState)) -> bool {
        let Some(slot) = self.slot(interface_id) else {
            return false;
        };
        if let Some(mut state) = slot.0.get() {
            f(&mut state);
            slot.0.set(Some(state));
        }
        true
    }

    /// Starts tracking an interface, or resets the pending nonce of an already
    /// tracked one.
    ///
    /// A newly tracked interface starts in CONFIG_UNLOCKED: interfaces leave the
    /// table only once they are back in CONFIG_UNLOCKED. GET_TDISP_VERSION does
    /// not change the TDI state, so an already tracked interface keeps its state.
    pub(crate) fn init_interface(&self, interface_id: InterfaceId) -> bool {
        if self.update(interface_id, |state| state.start_interface_nonce = None) {
            return true;
        }
        if let Some(slot) = self
            .interfaces
            .as_ref()
            .iter()
            .find(|slot| slot.0.get().is_none())
        {
            slot.0.set(Some(TdispInterfaceState::new(interface_id)));
            return true;
        }
        false
    }

    /// Records an accepted LOCK_INTERFACE: CONFIG_UNLOCKED -> CONFIG_LOCKED.
    pub(crate) fn lock_accepted(
        &self,
        interface_id: InterfaceId,
        nonce: [u8; START_INTERFACE_NONCE_SIZE],
    ) -> bool {
        self.update(interface_id, |state| {
            state.tdi_status = TdiStatus::ConfigLocked;
            state.start_interface_nonce = Some(nonce);
        })
    }

    /// Records an accepted START_INTERFACE: CONFIG_LOCKED -> RUN.
    pub(crate) fn start_accepted(&self, interface_id: InterfaceId) -> bool {
        self.update(interface_id, |state| {
            state.tdi_status = TdiStatus::Run;
            state.start_interface_nonce = None;
        })
    }

    /// Moves a CONFIG_LOCKED or RUN interface to ERROR and drops its pending
    /// nonce. Returns `true` if the interface transitioned.
    pub(crate) fn enter_error(&self, interface_id: InterfaceId) -> bool {
        let mut transitioned = false;
        self.update(interface_id, |state| {
            if matches!(state.tdi_status, TdiStatus::ConfigLocked | TdiStatus::Run) {
                state.tdi_status = TdiStatus::Error;
                state.start_interface_nonce = None;
                transitioned = true;
            }
        });
        transitioned
    }

    /// Stops tracking an interface; it is CONFIG_UNLOCKED from now on.
    pub(crate) fn release_interface(&self, interface_id: InterfaceId) {
        if let Some(slot) = self.slot(interface_id) {
            slot.0.set(None);
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct TdispInterfaceState {
    interface_id: InterfaceId,
    pub(crate) tdi_status: TdiStatus,
    pub(crate) start_interface_nonce: Option<[u8; START_INTERFACE_NONCE_SIZE]>,
}

impl TdispInterfaceState {
    const fn new(interface_id: InterfaceId) -> Self {
        Self {
            interface_id,
            tdi_status: TdiStatus::ConfigUnlocked,
            start_interface_nonce: None,
        }
    }
}
