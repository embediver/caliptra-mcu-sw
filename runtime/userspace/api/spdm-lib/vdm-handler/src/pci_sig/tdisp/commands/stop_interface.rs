// Licensed under the Apache-2.0 license

//! STOP_INTERFACE command handler.

use caliptra_mcu_spdm_traits::{McuResult, SpdmPalAlloc};

use crate::pci_sig::tdisp::{TdispDriver, TdispHandlerResult, TdispResponder, TdispSlot};
use caliptra_mcu_spdm_codec::vendor_defined::pci_sig::tdisp::{
    tdisp_error_code, TdiStatus, TdispCommand, TdispMessageHeader, TDISP_ERROR_UNSPECIFIED,
};

pub(crate) async fn handle<D, S, Alloc>(
    tdisp: &TdispResponder<D, S>,
    req_hdr: TdispMessageHeader,
    scratch: &Alloc,
) -> McuResult<TdispHandlerResult>
where
    D: TdispDriver,
    S: AsRef<[TdispSlot]>,
    Alloc: SpdmPalAlloc,
{
    if let Err(rejected) =
        tdisp.check_state(req_hdr.interface_id, TdispCommand::StopInterfaceRequest)
    {
        // STOP is not legal in CONFIG_UNLOCKED, but such an interface holds no
        // protocol state, so stop tracking it to free its slot.
        if tdisp
            .state
            .interface_state(req_hdr.interface_id)
            .is_some_and(|state| state.tdi_status == TdiStatus::ConfigUnlocked)
        {
            tdisp.state.release_interface(req_hdr.interface_id);
        }
        return Ok(rejected);
    }

    // An accepted STOP returns the TDI to CONFIG_UNLOCKED and ends tracking of the
    // interface; the requester sends GET_TDISP_VERSION before using it again. A
    // rejected STOP leaves the TDI state and any pending LOCK nonce unchanged.
    match tdisp
        .driver
        .stop_interface(req_hdr.interface_id.function_id, scratch)
        .await
    {
        Ok(0) => {
            tdisp.state.release_interface(req_hdr.interface_id);
            Ok(TdispHandlerResult::Response(0))
        }
        Ok(e) => Ok(TdispHandlerResult::Error(tdisp_error_code(e), 0)),
        Err(_) => Ok(TdispHandlerResult::Error(TDISP_ERROR_UNSPECIFIED, 0)),
    }
}
