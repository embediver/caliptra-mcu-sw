// Licensed under the Apache-2.0 license

//! GET_DEVICE_INTERFACE_STATE command handler.

use crate::pci_sig::VDM_BUFFER_TOO_SMALL;
use caliptra_mcu_spdm_traits::{McuResult, SpdmPalAlloc};

use crate::pci_sig::tdisp::{TdispDriver, TdispHandlerResult, TdispResponder, TdispSlot};
use caliptra_mcu_spdm_codec::vendor_defined::pci_sig::tdisp::{
    tdisp_error_code, TdiStatus, TdispMessageHeader, TDISP_ERROR_INVALID_INTERFACE_STATE,
    TDISP_ERROR_UNSPECIFIED, TDISP_HEADER_LEN,
};

pub(crate) async fn handle<D, S, Alloc>(
    tdisp: &TdispResponder<D, S>,
    req_hdr: TdispMessageHeader,
    scratch: &Alloc,
    out: &mut [u8],
) -> McuResult<TdispHandlerResult>
where
    D: TdispDriver,
    S: AsRef<[TdispSlot]>,
    Alloc: SpdmPalAlloc,
{
    let mut device_status = TdiStatus::Reserved;
    match tdisp
        .driver
        .get_device_interface_state(
            req_hdr.interface_id.function_id,
            scratch,
            &mut device_status,
        )
        .await
    {
        Ok(0) if device_status != TdiStatus::Reserved => {}
        Ok(0) => {
            return Ok(TdispHandlerResult::Error(
                TDISP_ERROR_INVALID_INTERFACE_STATE,
                0,
            ))
        }
        Ok(e) => return Ok(TdispHandlerResult::Error(tdisp_error_code(e), 0)),
        Err(_) => return Ok(TdispHandlerResult::Error(TDISP_ERROR_UNSPECIFIED, 0)),
    }

    // The responder's state is authoritative. The device may only move a
    // CONFIG_LOCKED or RUN interface to ERROR on its own, for example on an IDE
    // stream failure; pick that transition up here.
    if device_status == TdiStatus::Error {
        tdisp.state.enter_error(req_hdr.interface_id);
    }
    // Interfaces leave the table only once they are back in CONFIG_UNLOCKED.
    let tdi_status = tdisp
        .state
        .interface_state(req_hdr.interface_id)
        .map_or(TdiStatus::ConfigUnlocked, |state| state.tdi_status);

    *out.get_mut(TDISP_HEADER_LEN).ok_or(VDM_BUFFER_TOO_SMALL)? = tdi_status as u8;
    Ok(TdispHandlerResult::Response(1))
}
