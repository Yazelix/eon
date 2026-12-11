//! The laws of the management codec (ORB-C13), fuzzed with proptest. Every
//! message and record grows from the seed values in `super`, one of each
//! kind, by byte mutation. Each law is stated once, for every codec it binds.

use super::{client_messages, records, server_messages};
use orbit_protocol::management::{
    self as m, ClientMessage, Error, HEADER_BYTES, Record, ServerMessage,
};
use proptest::{
    prelude::*,
    sample::Index,
    test_runner::{Config, RngSeed},
};
use std::{fmt::Debug, ops::Range};

fn config() -> Config {
    Config {
        cases: 256,
        rng_seed: RngSeed::Fixed(0x0eb5_c013),
        failure_persistence: None,
        ..Config::default()
    }
}

type Len = fn(&[u8]) -> m::Result<Option<usize>>;
type Row = (Range<usize>, fn(&Error) -> bool);

/// One codec's functions; records have no frame length of their own.
struct Codec<T> {
    encode: fn(&T) -> m::Result<Vec<u8>>,
    decode: fn(&[u8]) -> m::Result<T>,
    len: Option<Len>,
}

const CLIENT: Codec<ClientMessage> = Codec {
    encode: m::encode_client_message,
    decode: m::decode_client_message,
    len: Some(m::client_message_len),
};
const SERVER: Codec<ServerMessage> = Codec {
    encode: m::encode_server_message,
    decode: m::decode_server_message,
    len: Some(m::server_message_len),
};
const RECORD: Codec<Record> = Codec {
    encode: m::encode_record,
    decode: m::decode_record,
    len: None,
};

impl<T: Clone + Debug + PartialEq> Codec<T> {
    fn bytes(&self, value: &T) -> Vec<u8> {
        (self.encode)(value).expect("a seed encodes")
    }

    fn encoded(&self, values: &[T]) -> Vec<Vec<u8>> {
        values.iter().map(|value| self.bytes(value)).collect()
    }

    /// The canonical law over every overwrite of one byte of `seed` with
    /// `value`, and every insertion (appending included) or removal of one
    /// payload byte with the payload length fixed up.
    fn sweep(&self, seed: &[u8], value: u8) -> Result<(), TestCaseError> {
        for at in 0..=seed.len() {
            for (cut, put) in [(1, Some(value)), (0, Some(value)), (1, None)] {
                let overwrite = cut == 1 && put.is_some();
                if at + cut > seed.len() || (!overwrite && at < HEADER_BYTES) {
                    continue;
                }
                let mut bytes = [&seed[..at], put.as_slice(), &seed[at + cut..]].concat();
                if !overwrite {
                    let payload = u32::try_from(bytes.len() - HEADER_BYTES).expect("small");
                    bytes[8..12].copy_from_slice(&payload.to_le_bytes());
                }
                self.accepts_only_canonical(&bytes)?;
            }
        }
        Ok(())
    }

    /// Every seed encodes and decodes to itself, and a message's frame length
    /// is its whole encoding when another frame follows it.
    fn seeds_round_trip(&self, seeds: &[T]) -> Result<(), TestCaseError> {
        for seed in seeds {
            let bytes = self.bytes(seed);
            prop_assert_eq!((self.decode)(&bytes), Ok(seed.clone()));
            if let Some(len) = self.len {
                prop_assert_eq!(len(&[&bytes[..], &bytes].concat()), Ok(Some(bytes.len())));
            }
        }
        Ok(())
    }

    /// Bytes that decode are the canonical encoding of their value; no input
    /// panics, and no frame length passes the largest kind's bound.
    fn accepts_only_canonical(&self, bytes: &[u8]) -> Result<(), TestCaseError> {
        if let Ok(value) = (self.decode)(bytes) {
            prop_assert_eq!((self.encode)(&value), Ok(bytes.to_vec()), "{:?}", value);
        }
        if let Some(Ok(Some(len))) = self.len.map(|len| len(bytes)) {
            prop_assert!(len <= m::MAX_HISTORY_MESSAGE_BYTES, "{len}");
        }
        Ok(())
    }

    /// A strict prefix is Truncated; below a header the frame length needs
    /// more bytes, and from the header on it is the whole frame's.
    fn refuses_prefix(&self, bytes: &[u8], cut: Index) -> Result<(), TestCaseError> {
        let cut = cut.index(bytes.len());
        prop_assert_eq!((self.decode)(&bytes[..cut]), Err(Error::Truncated));
        if let Some(len) = self.len {
            let whole = (cut >= HEADER_BYTES).then_some(bytes.len());
            prop_assert_eq!(len(&bytes[..cut]), Ok(whole));
        }
        Ok(())
    }

    /// A header field set to a value no encoder writes is refused with that
    /// field's error, the length function agreeing wherever it reads the
    /// field: magic, version, an unknown kind (`kinds` are the known ones),
    /// flags, or a payload length past every bound, before any payload read.
    fn refuses_header(&self, kinds: &[u8], mut bytes: Vec<u8>, row: usize, value: u32) {
        let rows: [Row; 5] = [
            (0..4, |error| *error == Error::InvalidMagic),
            (4..6, |error| {
                matches!(error, Error::UnsupportedVersion { .. })
            }),
            (6..7, |error| matches!(error, Error::InvalidTag { .. })),
            (7..8, |error| matches!(error, Error::InvalidFlags { .. })),
            (8..12, |error| {
                matches!(error, Error::PayloadTooLarge { .. })
            }),
        ];
        let (field, refused) = rows[row].clone();
        let wrong = (value | u32::from(row == 4) << 31).to_le_bytes();
        let wrong = &wrong[..field.len()];
        if bytes[field.clone()] == *wrong || (row == 2 && kinds.contains(&wrong[0])) {
            return;
        }
        bytes[field].copy_from_slice(wrong);
        let decoded = (self.decode)(&bytes);
        assert!(decoded.as_ref().is_err_and(refused), "{decoded:?}");
        if let Some(len) = self.len.filter(|_| row != 2) {
            let measured = len(&bytes);
            assert!(measured.as_ref().is_err_and(refused), "{measured:?}");
        }
    }
}

/// The known kinds: the kind byte of every seed.
fn kinds(seeds: &[Vec<u8>]) -> Vec<u8> {
    seeds.iter().map(|bytes| bytes[6]).collect()
}

proptest! {
    #![proptest_config(config())]

    /// ORB-C13: bytes that decode are exactly the canonical encoding of what
    /// they decode to, so no value has a second spelling; no input panics,
    /// and no frame length passes the largest kind's bound.
    #[test]
    fn management_decoders_accept_only_canonical_bytes(
        noise in prop::collection::vec(any::<u8>(), 0..=64),
        seed in any::<Index>(),
        value in prop_oneof![0u8..=2, Just(0x80), Just(0xff), any::<u8>()],
    ) {
        CLIENT.accepts_only_canonical(&noise)?;
        SERVER.accepts_only_canonical(&noise)?;
        RECORD.accepts_only_canonical(&noise)?;
        CLIENT.sweep(&CLIENT.bytes(seed.get(&client_messages())), value)?;
        SERVER.sweep(&SERVER.bytes(seed.get(&server_messages())), value)?;
        RECORD.sweep(&RECORD.bytes(seed.get(&records())), value)?;
    }

    /// ORB-C13 (malformed, incompatible and overflowing input fails closed):
    /// a strict prefix is Truncated, and a wrong magic, version, kind, flags
    /// or payload length is refused with its own error, before any payload
    /// is read where the header alone shows it.
    #[test]
    fn management_decoders_refuse_without_panic(
        seed in any::<Index>(),
        cut in any::<Index>(),
        row in 0usize..5,
        value in any::<u32>(),
    ) {
        let client = CLIENT.encoded(&client_messages());
        let server = SERVER.encoded(&server_messages());
        let record = RECORD.encoded(&records());
        CLIENT.refuses_prefix(seed.get(&client), cut)?;
        SERVER.refuses_prefix(seed.get(&server), cut)?;
        RECORD.refuses_prefix(seed.get(&record), cut)?;
        CLIENT.refuses_header(&kinds(&client), seed.get(&client).clone(), row, value);
        SERVER.refuses_header(&kinds(&server), seed.get(&server).clone(), row, value);
        RECORD.refuses_header(&kinds(&record), seed.get(&record).clone(), row, value);
    }
}

/// ORB-C13: every seed, one or more of each kind, encodes and decodes to
/// itself, and a message's frame length is its whole encoding whatever frame
/// follows it, so frames are self-delimiting. The canonical law above extends
/// this to every mutant that decodes.
#[test]
fn management_values_round_trip() -> Result<(), TestCaseError> {
    CLIENT.seeds_round_trip(&client_messages())?;
    SERVER.seeds_round_trip(&server_messages())?;
    RECORD.seeds_round_trip(&records())
}
