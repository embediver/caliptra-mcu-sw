# TDISP (TEE Device Interface Security Protocol) Support

Caliptra Subsystem supports handling of TDISP messages by processing them as VENDOR_DEFINED_REQUEST/VENDOR_DEFINED_RESPONSE message payloads. These messages are transported and processed within the secure session established between the host and the TDISP device as specified by Secured CMA/SPDM.

To facilitate the TDISP protocol, devices provide a platform implementation of the `TdispDriver` trait from `caliptra-mcu-spdm-vdm-handler::pci_sig::tdisp`. The responder owns the TDISP wire-format handling, command dispatch, and protocol state; the driver supplies device-specific operations such as capabilities, interface state transitions, nonce generation, and interface report contents.

The responder owns the TDI state machine of each tracked interface, so that every platform enforces it the same way. Before calling the driver, it checks that the request is legal in the interface's current TDI state and otherwise returns INVALID_INTERFACE_STATE:

| Request                                                        | Legal TDI states             | Transition after the driver accepts |
|----------------------------------------------------------------|------------------------------|-------------------------------------|
| GET_TDISP_VERSION, GET_TDISP_CAPABILITIES                      | any                          | none                                |
| GET_DEVICE_INTERFACE_STATE                                     | any                          | none                                |
| LOCK_INTERFACE_REQUEST                                         | CONFIG_UNLOCKED              | CONFIG_LOCKED                       |
| GET_DEVICE_INTERFACE_REPORT                                    | CONFIG_LOCKED, RUN           | none                                |
| START_INTERFACE_REQUEST                                        | CONFIG_LOCKED                | RUN                                 |
| STOP_INTERFACE_REQUEST                                         | CONFIG_LOCKED, RUN, ERROR    | CONFIG_UNLOCKED                     |
| BIND_P2P_STREAM, UNBIND_P2P_STREAM, SET_MMIO_ATTRIBUTE         | RUN                          | not supported (UNSUPPORTED_REQUEST) |

A transition is applied only when the driver accepts the request; a rejected request leaves the TDI state unchanged. A newly tracked interface starts in CONFIG_UNLOCKED, and GET_TDISP_VERSION does not change the state of an already tracked interface. GET_DEVICE_INTERFACE_STATE reports the responder's state, but also queries the driver: if the driver reports ERROR for a CONFIG_LOCKED or RUN interface, for example after an IDE stream failure detected by the device, the interface moves to ERROR. An interface leaves ERROR only through STOP_INTERFACE.

START_INTERFACE must carry the nonce from the last accepted LOCK_INTERFACE. That nonce is cleared when the driver accepts START_INTERFACE, when GET_TDISP_VERSION is sent again, when the interface moves to ERROR, or when the responder stops tracking the interface; a rejected LOCK_INTERFACE or START_INTERFACE leaves it unchanged.

The responder tracks active interfaces in a fixed-capacity slot table. `TdispResponder::new` uses an inline table of `MAX_TDISP_INTERFACES` (64) slots, while `TdispResponder::with_storage` accepts caller-supplied `TdispSlot` storage (an owned `[TdispSlot; N]` array or exclusively borrowed `&mut [TdispSlot]` slice) so platforms can size the table for their interface count. Successful construction clears all slots, discarding previously tracked interfaces and pending nonces. The storage is owned or exclusively borrowed for the responder's lifetime and cannot be shared with another live responder. GET_TDISP_VERSION starts tracking an interface and returns INVALID_INTERFACE when no slot is free. LOCK_INTERFACE, GET_DEVICE_INTERFACE_REPORT, START_INTERFACE, and STOP_INTERFACE return INVALID_INTERFACE for an interface that is not tracked; GET_DEVICE_INTERFACE_STATE reports an untracked interface as CONFIG_UNLOCKED. An accepted STOP_INTERFACE stops tracking the interface, so the requester sends GET_TDISP_VERSION again before using it again. If the driver rejects STOP_INTERFACE, the interface, its TDI state, and any pending nonce stay tracked. STOP_INTERFACE for an interface in CONFIG_UNLOCKED returns INVALID_INTERFACE_STATE without calling the driver and also stops tracking the interface.

The relevant public driver API is summarized below.

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum TdispDriverError {
    InvalidArgument = 0x01,
    NoMemory = 0x02,
    GetTdispCapabilitiesFail = 0x03,
    GetDeviceInterfaceStateFail = 0x04,
    LockInterfaceReqFail = 0x05,
    StartInterfaceReqFail = 0x06,
    StopInterfaceReqFail = 0x07,
    GetInterfaceReportFail = 0x08,
    GetMmioRangesFail = 0x09,
    FunctionNotImplemented = 0x0A,
}

pub type TdispDriverResult<T> = Result<T, TdispDriverError>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FunctionId(pub u32);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TdispReqCapabilities {
    pub tsm_caps: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TdispRespCapabilities {
    pub dsm_capabilities: u32,
    pub req_msgs_supported: [u8; 16],
    pub lock_interface_flags_supported: u16,
    pub dev_addr_width: u8,
    pub num_req_this: u8,
    pub num_req_all: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TdispLockInterfaceFlags(pub u16);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TdispLockInterfaceParam {
    pub flags: TdispLockInterfaceFlags,
    pub default_stream_id: u8,
    pub reserved: u8,
    pub mmio_reporting_offset: [u8; 8],
    pub bind_p2p_addr_mask: [u8; 8],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum TdiStatus {
    #[default]
    ConfigUnlocked = 0,
    ConfigLocked = 1,
    Run = 2,
    Error = 3,
    Reserved = 0xff,
}

#[allow(async_fn_in_trait)]
pub trait TdispDriver {
    /// Fills `out` with a START_INTERFACE nonce.
    async fn generate_start_interface_nonce<Alloc>(
        &self,
        scratch: &Alloc,
        out: &mut [u8; START_INTERFACE_NONCE_SIZE],
    ) -> TdispDriverResult<()>
    where
        Alloc: SpdmPalAlloc;

    /// Gets responder capabilities.
    async fn get_capabilities<Alloc>(
        &self,
        req_caps: TdispReqCapabilities,
        scratch: &Alloc,
        resp_caps: &mut TdispRespCapabilities,
    ) -> TdispDriverResult<u32>
    where
        Alloc: SpdmPalAlloc;

    /// Locks an interface.
    async fn lock_interface<Alloc>(
        &self,
        function_id: FunctionId,
        param: TdispLockInterfaceParam,
        scratch: &Alloc,
    ) -> TdispDriverResult<u32>
    where
        Alloc: SpdmPalAlloc;

    /// Returns the total device interface report length.
    async fn get_device_interface_report_len<Alloc>(
        &self,
        function_id: FunctionId,
        scratch: &Alloc,
        intf_report_len: &mut u16,
    ) -> TdispDriverResult<u32>
    where
        Alloc: SpdmPalAlloc;

    /// Copies a device interface report portion.
    async fn get_device_interface_report<Alloc>(
        &self,
        function_id: FunctionId,
        offset: u16,
        scratch: &Alloc,
        report: &mut [u8],
        copied: &mut usize,
    ) -> TdispDriverResult<u32>
    where
        Alloc: SpdmPalAlloc;

    /// Gets the current device interface state.
    ///
    /// Called for GET_DEVICE_INTERFACE_STATE. The responder reports its own TDI
    /// state; a reported `TdiStatus::Error` moves a CONFIG_LOCKED or RUN interface
    /// to ERROR, so the device can signal errors it detected on its own. Other
    /// reported values are ignored, except `TdiStatus::Reserved`, which fails the
    /// request with `TDISP_ERROR_INVALID_INTERFACE_STATE`.
    async fn get_device_interface_state<Alloc>(
        &self,
        function_id: FunctionId,
        scratch: &Alloc,
        tdi_state: &mut TdiStatus,
    ) -> TdispDriverResult<u32>
    where
        Alloc: SpdmPalAlloc;

    /// Starts an interface.
    async fn start_interface<Alloc>(
        &self,
        function_id: FunctionId,
        scratch: &Alloc,
    ) -> TdispDriverResult<u32>
    where
        Alloc: SpdmPalAlloc;

    /// Stops an interface.
    async fn stop_interface<Alloc>(
        &self,
        function_id: FunctionId,
        scratch: &Alloc,
    ) -> TdispDriverResult<u32>
    where
        Alloc: SpdmPalAlloc;
}
```
