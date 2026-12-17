// Licensed under the Apache-2.0 license

//! LOCK_INTERFACE command handler.

use crate::pci_sig::VDM_BUFFER_TOO_SMALL;
use caliptra_mcu_spdm_traits::{McuResult, SpdmPalAlloc};

use crate::pci_sig::tdisp::{TdispDriver, TdispHandlerResult, TdispResponder, TdispSlot};
use caliptra_mcu_spdm_codec::vendor_defined::pci_sig::tdisp::{
    tdisp_error_code, TdispCommand, TdispLockInterfaceParam, TdispMessageHeader,
    START_INTERFACE_NONCE_SIZE, TDISP_ERROR_INSUFFICIENT_ENTROPY, TDISP_ERROR_UNSPECIFIED,
    TDISP_HEADER_LEN,
};

pub(crate) async fn handle<D, S, Alloc>(
    tdisp: &TdispResponder<D, S>,
    req_hdr: TdispMessageHeader,
    req_payload: &[u8],
    scratch: &Alloc,
    out: &mut [u8],
) -> McuResult<TdispHandlerResult>
where
    D: TdispDriver,
    S: AsRef<[TdispSlot]>,
    Alloc: SpdmPalAlloc,
{
    if let Err(rejected) = tdisp.check_state(req_hdr.interface_id, TdispCommand::LockInterface) {
        return Ok(rejected);
    }

    let nonce = out
        .get_mut(TDISP_HEADER_LEN..TDISP_HEADER_LEN + START_INTERFACE_NONCE_SIZE)
        .ok_or(VDM_BUFFER_TOO_SMALL)?;
    let nonce: &mut [u8; START_INTERFACE_NONCE_SIZE] =
        nonce.try_into().map_err(|_| VDM_BUFFER_TOO_SMALL)?;
    if tdisp
        .driver
        .generate_start_interface_nonce(scratch, nonce)
        .await
        .is_err()
    {
        return Ok(TdispHandlerResult::Error(
            TDISP_ERROR_INSUFFICIENT_ENTROPY,
            0,
        ));
    }

    let param = TdispLockInterfaceParam::decode(req_payload)?;
    match tdisp
        .driver
        .lock_interface(req_hdr.interface_id.function_id, param, scratch)
        .await
    {
        Ok(0) => {
            // Only an accepted LOCK moves the TDI to CONFIG_LOCKED and replaces
            // the nonce that START_INTERFACE expects.
            tdisp.state.lock_accepted(req_hdr.interface_id, *nonce);
            Ok(TdispHandlerResult::Response(START_INTERFACE_NONCE_SIZE))
        }
        Ok(e) => Ok(TdispHandlerResult::Error(tdisp_error_code(e), 0)),
        Err(_) => Ok(TdispHandlerResult::Error(TDISP_ERROR_UNSPECIFIED, 0)),
    }
}
