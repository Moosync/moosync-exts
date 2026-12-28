//! Discord local IPC socket framing and JSON request/response transport.

use moosync_edk::{MoosyncError, MoosyncResult, info, socket::SocketClient};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

const FIXED_NONCE: &str = "00000000-0000-0000-0000-000000000000";

#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Handshake = 0,
    Frame = 1,
    Close = 2,
}

impl Operation {
    fn from_u32(val: u32) -> Self {
        match val {
            0 => Self::Handshake,
            1 => Self::Frame,
            _ => Self::Close,
        }
    }
}

#[derive(Debug)]
pub struct DecodedData<T> {
    pub op: Operation,
    pub data: T,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct HandshakeRequest {
    pub v: u8,
    pub client_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct HandshakeResponse {
    pub data: Value,
}

pub struct Sock {
    client: SocketClient,
}

impl Sock {
    pub fn new(client: SocketClient) -> Self {
        Self { client }
    }

    fn encode<T: Serialize>(op: Operation, data: T) -> MoosyncResult<Vec<u8>> {
        let data_string =
            serde_json::to_string(&data).map_err(|e| MoosyncError::String(e.to_string()))?;
        let len = data_string.len();
        let mut packet = Vec::with_capacity(8 + len);
        packet.extend_from_slice(&(op as i32).to_le_bytes());
        packet.extend_from_slice(&(len as i32).to_le_bytes());
        packet.extend_from_slice(data_string.as_bytes());
        info!("encoded and writing {data_string}");
        Ok(packet)
    }

    pub fn read_and_decode<T: DeserializeOwned>(&self) -> MoosyncResult<DecodedData<T>> {
        info!("Reading from sock {}", self.client.sock_id);
        let data = self.client.read(8)?;
        if data.len() < 8 {
            return Err("Packet not big enough to be decoded".into());
        }
        let op = Operation::from_u32(u32::from_le_bytes(data[0..4].try_into().unwrap()));
        let len = u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize;
        let buf = self.client.read(len as u64)?;
        info!("Read buf {:?}", std::str::from_utf8(&buf));
        let data: T =
            serde_json::from_slice(&buf).map_err(|e| MoosyncError::String(e.to_string()))?;
        Ok(DecodedData { op, data })
    }

    pub fn write<T: Serialize>(&self, op: Operation, data: T) -> MoosyncResult<()> {
        let encoded = Self::encode(op, data)?;
        let _ = self.client.write(&encoded)?;
        Ok(())
    }

    pub fn request<T: Serialize>(&self, cmd: &str, args: T) -> MoosyncResult<()> {
        #[derive(Serialize)]
        struct Request<'a, T: Serialize> {
            cmd: &'a str,
            args: T,
            nonce: &'a str,
        }

        self.write(
            Operation::Frame,
            Request {
                cmd,
                args,
                nonce: FIXED_NONCE,
            },
        )?;
        let resp = self.read_and_decode::<Value>()?;
        info!("Got response {resp:?}");
        Ok(())
    }
}
