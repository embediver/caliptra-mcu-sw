// Licensed under the Apache-2.0 license

//! START_INTERFACE command handler.

use caliptra_mcu_spdm_traits::{McuResult, SpdmPalAlloc};

use crate::pci_sig::tdisp::{TdispDriver, TdispHandlerResult, TdispResponder, TdispSlot};
use caliptra_mcu_spdm_codec::vendor_defined::pci_sig::tdisp::{
    ct_eq, tdisp_error_code, TdispCommand, TdispMessageHeader, TDISP_ERROR_INVALID_INTERFACE_STATE,
    TDISP_ERROR_UNSPECIFIED,
};

pub(crate) async fn handle<D, S, Alloc>(
    tdisp: &TdispResponder<D, S>,
    req_hdr: TdispMessageHeader,
    req_payload: &[u8],
    scratch: &Alloc,
) -> McuResult<TdispHandlerResult>
where
    D: TdispDriver,
    S: AsRef<[TdispSlot]>,
    Alloc: SpdmPalAlloc,
{
    let interface_state =
        match tdisp.check_state(req_hdr.interface_id, TdispCommand::StartInterfaceRequest) {
            Ok(state) => state,
            Err(rejected) => return Ok(rejected),
        };
    let Some(expected_nonce) = interface_state.start_interface_nonce else {
        return Ok(TdispHandlerResult::Error(
            TDISP_ERROR_INVALID_INTERFACE_STATE,
            0,
        ));
    };
    if !ct_eq(&expected_nonce, req_payload) {
        return Ok(TdispHandlerResult::Error(
            TDISP_ERROR_INVALID_INTERFACE_STATE,
            0,
        ));
    }
    match tdisp
        .driver
        .start_interface(req_hdr.interface_id.function_id, scratch)
        .await
    {
        Ok(0) => {
            tdisp.state.start_accepted(req_hdr.interface_id);
            Ok(TdispHandlerResult::Response(0))
        }
        Ok(e) => Ok(TdispHandlerResult::Error(tdisp_error_code(e), 0)),
        Err(_) => Ok(TdispHandlerResult::Error(TDISP_ERROR_UNSPECIFIED, 0)),
    }
}
