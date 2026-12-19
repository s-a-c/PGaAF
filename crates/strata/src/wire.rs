use bytes::{BufMut, BytesMut};
use pgaaf_core_axioms::{
    CommandReceiptV1, PgDomainValue, PgEnumLabel, PgTstzRange, Sha256Digest,
};
use postgres_types::{FromSql, FromSqlOwned, IsNull, Kind, ToSql, Type, to_sql_checked};
use serde_json::Value;
use std::error::Error;
use std::fmt;
use uuid::Uuid;

/// PostgreSQL binary range flag for canonical finite half-open `[start, end)` (`RANGE_LB_INC`).
const PG_RANGE_LB_INC: u8 = 0x02;

/// Coherent wire wrapper for core value types (`Sha256Digest`, `PgTstzRange`, `CommandReceiptV1`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[repr(transparent)]
pub struct PgWire<T>(pub T);

/// Coherent wire wrapper for Forma-generated PostgreSQL enum ADTs (`PgEnumLabel`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct PgEnumWire<T: PgEnumLabel>(pub T);

/// Coherent wire wrapper for Forma-generated PostgreSQL domain newtypes (`PgDomainValue`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[repr(transparent)]
pub struct PgDomainWire<T: PgDomainValue>(pub T);

fn unwrap_domain(ty: &Type) -> &Type {
    let mut cur = ty;
    while let Kind::Domain(inner) = cur.kind() {
        cur = inner;
    }
    cur
}

fn schema_matches(expected: &str, actual: &str) -> bool {
    if actual == expected {
        return true;
    }
    expected == "pg_temp" && (actual == "pg_temp" || actual.starts_with("pg_temp_"))
}

impl ToSql for PgWire<Sha256Digest> {
    fn to_sql(
        &self,
        _ty: &Type,
        out: &mut BytesMut,
    ) -> Result<IsNull, Box<dyn Error + Sync + Send>> {
        out.extend_from_slice(self.0.as_bytes());
        Ok(IsNull::No)
    }

    fn accepts(ty: &Type) -> bool {
        unwrap_domain(ty) == &Type::BYTEA
    }

    to_sql_checked!();
}

impl<'a> FromSql<'a> for PgWire<Sha256Digest> {
    fn from_sql(_ty: &Type, raw: &'a [u8]) -> Result<Self, Box<dyn Error + Sync + Send>> {
        let arr: [u8; 32] = raw
            .try_into()
            .map_err(|_| format!("expected 32-byte SHA-256 digest, got {} bytes", raw.len()))?;
        Ok(Self(Sha256Digest::from_bytes(arr)))
    }

    fn accepts(ty: &Type) -> bool {
        unwrap_domain(ty) == &Type::BYTEA
    }
}

impl ToSql for PgWire<PgTstzRange> {
    fn to_sql(
        &self,
        _ty: &Type,
        out: &mut BytesMut,
    ) -> Result<IsNull, Box<dyn Error + Sync + Send>> {
        let (start_us, end_us) = self.0.to_pg_micros();
        out.reserve(25);
        out.put_u8(PG_RANGE_LB_INC);
        out.put_i32(8);
        out.put_i64(start_us);
        out.put_i32(8);
        out.put_i64(end_us);
        Ok(IsNull::No)
    }

    fn accepts(ty: &Type) -> bool {
        unwrap_domain(ty) == &Type::TSTZ_RANGE
    }

    to_sql_checked!();
}

impl<'a> FromSql<'a> for PgWire<PgTstzRange> {
    fn from_sql(_ty: &Type, raw: &'a [u8]) -> Result<Self, Box<dyn Error + Sync + Send>> {
        if raw.len() != 25 {
            return Err(format!(
                "expected 25-byte canonical half-open tstzrange, got {} bytes",
                raw.len()
            )
            .into());
        }
        let flags = raw[0];
        if flags != PG_RANGE_LB_INC {
            return Err(format!(
                "expected canonical half-open tstzrange flags 0x{PG_RANGE_LB_INC:02x}, got 0x{flags:02x}"
            )
            .into());
        }
        let lower_len = i32::from_be_bytes(raw[1..5].try_into()?);
        let start_us = i64::from_be_bytes(raw[5..13].try_into()?);
        let upper_len = i32::from_be_bytes(raw[13..17].try_into()?);
        let end_us = i64::from_be_bytes(raw[17..25].try_into()?);
        if lower_len != 8 || upper_len != 8 {
            return Err(format!(
                "expected 8-byte tstzrange bounds, got lower={lower_len} upper={upper_len}"
            )
            .into());
        }
        let range = PgTstzRange::from_pg_micros(start_us, end_us)?;
        Ok(Self(range))
    }

    fn accepts(ty: &Type) -> bool {
        unwrap_domain(ty) == &Type::TSTZ_RANGE
    }
}

fn composite_receipt_fields(ty: &Type) -> Option<&[postgres_types::Field]> {
    let base = unwrap_domain(ty);
    match base.kind() {
        Kind::Composite(fields) if fields.len() == 4 => {
            if unwrap_domain(fields[0].type_()) == &Type::UUID
                && unwrap_domain(fields[1].type_()) == &Type::INT8
                && unwrap_domain(fields[2].type_()) == &Type::BOOL
                && unwrap_domain(fields[3].type_()) == &Type::JSONB
            {
                Some(fields.as_slice())
            } else {
                None
            }
        }
        _ => None,
    }
}

fn write_composite_field<T: ToSql>(
    field: &postgres_types::Field,
    value: &T,
    out: &mut BytesMut,
) -> Result<(), Box<dyn Error + Sync + Send>> {
    let mut buf = BytesMut::new();
    let is_null = value.to_sql(unwrap_domain(field.type_()), &mut buf)?;
    out.put_u32(field.type_().oid());
    match is_null {
        IsNull::Yes => out.put_i32(-1),
        IsNull::No => {
            let len: i32 = buf
                .len()
                .try_into()
                .map_err(|_| "composite field exceeds i32 length")?;
            out.put_i32(len);
            out.extend_from_slice(&buf);
        }
    }
    Ok(())
}

fn read_composite_field<'a>(
    raw: &'a [u8],
    cursor: &mut usize,
    field_name: &str,
) -> Result<&'a [u8], Box<dyn Error + Sync + Send>> {
    if *cursor + 8 > raw.len() {
        return Err(format!("truncated composite header for field `{field_name}`").into());
    }
    let _oid = u32::from_be_bytes(raw[*cursor..*cursor + 4].try_into()?);
    let len = i32::from_be_bytes(raw[*cursor + 4..*cursor + 8].try_into()?);
    *cursor += 8;
    if len < 0 {
        return Err(format!("unexpected NULL in non-null receipt field `{field_name}`").into());
    }
    let len = len as usize;
    if *cursor + len > raw.len() {
        return Err(format!("truncated composite payload for field `{field_name}`").into());
    }
    let slice = &raw[*cursor..*cursor + len];
    *cursor += len;
    Ok(slice)
}

impl ToSql for PgWire<CommandReceiptV1> {
    fn to_sql(
        &self,
        ty: &Type,
        out: &mut BytesMut,
    ) -> Result<IsNull, Box<dyn Error + Sync + Send>> {
        let fields = composite_receipt_fields(ty)
            .ok_or_else(|| format!("type `{}` is not a CommandReceiptV1 composite", ty.name()))?;
        out.put_i32(4);
        write_composite_field(&fields[0], &self.0.public_id, out)?;
        write_composite_field(&fields[1], &self.0.ledger_seq, out)?;
        write_composite_field(&fields[2], &self.0.replayed, out)?;
        write_composite_field(&fields[3], &self.0.detail, out)?;
        Ok(IsNull::No)
    }

    fn accepts(ty: &Type) -> bool {
        composite_receipt_fields(ty).is_some()
    }

    to_sql_checked!();
}

impl<'a> FromSql<'a> for PgWire<CommandReceiptV1> {
    fn from_sql(ty: &Type, raw: &'a [u8]) -> Result<Self, Box<dyn Error + Sync + Send>> {
        let fields = composite_receipt_fields(ty)
            .ok_or_else(|| format!("type `{}` is not a CommandReceiptV1 composite", ty.name()))?;
        if raw.len() < 4 {
            return Err("truncated CommandReceiptV1 composite header".into());
        }
        let num_fields = i32::from_be_bytes(raw[0..4].try_into()?);
        if num_fields != 4 {
            return Err(format!(
                "expected 4 fields in CommandReceiptV1 composite, got {num_fields}"
            )
            .into());
        }
        let mut cursor = 4usize;
        let f0 = read_composite_field(raw, &mut cursor, "public_id")?;
        let public_id = Uuid::from_sql(unwrap_domain(fields[0].type_()), f0)?;

        let f1 = read_composite_field(raw, &mut cursor, "ledger_seq")?;
        let ledger_seq = i64::from_sql(unwrap_domain(fields[1].type_()), f1)?;

        let f2 = read_composite_field(raw, &mut cursor, "replayed")?;
        let replayed = bool::from_sql(unwrap_domain(fields[2].type_()), f2)?;

        let f3 = read_composite_field(raw, &mut cursor, "detail")?;
        let detail = Value::from_sql(unwrap_domain(fields[3].type_()), f3)?;

        if cursor != raw.len() {
            return Err(format!(
                "unexpected {} trailing bytes in CommandReceiptV1 composite",
                raw.len() - cursor
            )
            .into());
        }

        Ok(Self(CommandReceiptV1 {
            public_id,
            ledger_seq,
            replayed,
            detail,
        }))
    }

    fn accepts(ty: &Type) -> bool {
        composite_receipt_fields(ty).is_some()
    }
}

impl<T> ToSql for PgEnumWire<T>
where
    T: PgEnumLabel + fmt::Debug + Sync,
{
    fn to_sql(
        &self,
        _ty: &Type,
        out: &mut BytesMut,
    ) -> Result<IsNull, Box<dyn Error + Sync + Send>> {
        out.extend_from_slice(self.0.as_pg_label().as_bytes());
        Ok(IsNull::No)
    }

    fn accepts(ty: &Type) -> bool {
        let base = unwrap_domain(ty);
        matches!(base.kind(), Kind::Enum(_))
            && schema_matches(T::TYPE_SCHEMA, base.schema())
            && base.name() == T::TYPE_NAME
    }

    to_sql_checked!();
}

impl<'a, T> FromSql<'a> for PgEnumWire<T>
where
    T: PgEnumLabel + fmt::Debug + Sync,
{
    fn from_sql(_ty: &Type, raw: &'a [u8]) -> Result<Self, Box<dyn Error + Sync + Send>> {
        let label = std::str::from_utf8(raw)?;
        let val = T::from_pg_label(label)?;
        Ok(Self(val))
    }

    fn accepts(ty: &Type) -> bool {
        let base = unwrap_domain(ty);
        matches!(base.kind(), Kind::Enum(_))
            && schema_matches(T::TYPE_SCHEMA, base.schema())
            && base.name() == T::TYPE_NAME
    }
}

impl<T> ToSql for PgDomainWire<T>
where
    T: PgDomainValue + fmt::Debug + Sync,
    T::Base: ToSql + Sync,
{
    fn to_sql(
        &self,
        ty: &Type,
        out: &mut BytesMut,
    ) -> Result<IsNull, Box<dyn Error + Sync + Send>> {
        let base_ty = match ty.kind() {
            Kind::Domain(inner) => inner,
            _ => ty,
        };
        self.0.as_base().to_sql(base_ty, out)
    }

    fn accepts(ty: &Type) -> bool {
        match ty.kind() {
            Kind::Domain(inner) => {
                schema_matches(T::TYPE_SCHEMA, ty.schema())
                    && ty.name() == T::TYPE_NAME
                    && <T::Base as ToSql>::accepts(inner)
            }
            _ => <T::Base as ToSql>::accepts(ty),
        }
    }

    to_sql_checked!();
}

impl<'a, T> FromSql<'a> for PgDomainWire<T>
where
    T: PgDomainValue + fmt::Debug + Sync,
    T::Base: FromSqlOwned + Sync,
{
    fn from_sql(ty: &Type, raw: &'a [u8]) -> Result<Self, Box<dyn Error + Sync + Send>> {
        let base_ty = match ty.kind() {
            Kind::Domain(inner) => inner,
            _ => ty,
        };
        let base = <T::Base as FromSql>::from_sql(base_ty, raw)?;
        let val = T::try_from_base(base)?;
        Ok(Self(val))
    }

    fn accepts(ty: &Type) -> bool {
        match ty.kind() {
            Kind::Domain(inner) => {
                schema_matches(T::TYPE_SCHEMA, ty.schema())
                    && ty.name() == T::TYPE_NAME
                    && <T::Base as FromSql>::accepts(inner)
            }
            _ => <T::Base as FromSql>::accepts(ty),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pgaaf_core_axioms::DomainValidationError;
    use postgres_types::Field;
    use serde_json::json;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum SampleStatus {
        Open,
        Done,
    }

    impl PgEnumLabel for SampleStatus {
        const TYPE_SCHEMA: &'static str = "desk";
        const TYPE_NAME: &'static str = "work_item_status";

        fn as_pg_label(&self) -> &'static str {
            match self {
                Self::Open => "open",
                Self::Done => "done",
            }
        }

        fn from_pg_label(raw: &str) -> Result<Self, DomainValidationError> {
            match raw {
                "open" => Ok(Self::Open),
                "done" => Ok(Self::Done),
                other => Err(DomainValidationError::UnknownEnumLabel {
                    type_name: "desk.work_item_status",
                    label: other.to_string(),
                }),
            }
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    struct SampleTitle(String);

    impl PgDomainValue for SampleTitle {
        const TYPE_SCHEMA: &'static str = "desk";
        const TYPE_NAME: &'static str = "work_title";
        type Base = String;

        fn as_base(&self) -> &Self::Base {
            &self.0
        }

        fn try_from_base(raw: Self::Base) -> Result<Self, DomainValidationError> {
            if raw.is_empty() {
                return Err(DomainValidationError::EmptyValue);
            }
            Ok(Self(raw))
        }
    }

    #[test]
    fn sha256_wire_unwraps_domain_and_rejects_wrong_length() {
        let dom = Type::new(
            "sha256_bytes".into(),
            90001,
            Kind::Domain(Type::BYTEA),
            "runtime".into(),
        );
        assert!(<PgWire<Sha256Digest> as ToSql>::accepts(&dom));
        assert!(<PgWire<Sha256Digest> as FromSql>::accepts(&dom));

        let digest = Sha256Digest::from_bytes([0x5A; 32]);
        let mut buf = BytesMut::new();
        PgWire(digest).to_sql_checked(&dom, &mut buf).unwrap();
        assert_eq!(buf.len(), 32);

        let decoded = <PgWire<Sha256Digest> as FromSql>::from_sql(&dom, &buf).unwrap();
        assert_eq!(decoded.0, digest);
        assert!(<PgWire<Sha256Digest> as FromSql>::from_sql(&dom, &[0u8; 31]).is_err());
    }

    #[test]
    fn tstzrange_wire_unwraps_domain_and_enforces_half_open_flags() {
        let dom = Type::new(
            "bounded_tstzrange".into(),
            90002,
            Kind::Domain(Type::TSTZ_RANGE),
            "runtime".into(),
        );
        assert!(<PgWire<PgTstzRange> as ToSql>::accepts(&dom));
        let range = PgTstzRange::parse_rfc3339_bounds(
            "2026-06-01T10:00:00.123456Z",
            "2026-06-01T11:30:00.654321Z",
        )
        .unwrap();

        let mut buf = BytesMut::new();
        PgWire(range).to_sql_checked(&dom, &mut buf).unwrap();
        assert_eq!(buf.len(), 25);
        assert_eq!(buf[0], PG_RANGE_LB_INC);

        let decoded = <PgWire<PgTstzRange> as FromSql>::from_sql(&dom, &buf).unwrap();
        assert_eq!(decoded.0, range);

        // Non-canonical closed range flag (0x06) must fail decode.
        buf[0] = 0x06;
        assert!(<PgWire<PgTstzRange> as FromSql>::from_sql(&dom, &buf).is_err());
    }

    #[test]
    fn command_receipt_wire_roundtrips_through_domain_over_composite_and_rejects_null_field() {
        let json_dom = Type::new(
            "no_null_jsonb_object".into(),
            90003,
            Kind::Domain(Type::JSONB),
            "runtime".into(),
        );
        let comp = Type::new(
            "command_receipt_v1".into(),
            90004,
            Kind::Composite(vec![
                Field::new("public_id".into(), Type::UUID),
                Field::new("ledger_seq".into(), Type::INT8),
                Field::new("replayed".into(), Type::BOOL),
                Field::new("detail".into(), json_dom),
            ]),
            "runtime".into(),
        );
        let strict_dom = Type::new(
            "strict_command_receipt_v1".into(),
            90005,
            Kind::Domain(comp),
            "runtime".into(),
        );
        assert!(<PgWire<CommandReceiptV1> as ToSql>::accepts(&strict_dom));
        assert!(<PgWire<CommandReceiptV1> as FromSql>::accepts(&strict_dom));

        let receipt = CommandReceiptV1 {
            public_id: Uuid::now_v7(),
            ledger_seq: 7,
            replayed: true,
            detail: json!({"entity": "work_item", "receipt_digest": "abc"}),
        };
        let mut buf = BytesMut::new();
        PgWire(receipt.clone())
            .to_sql_checked(&strict_dom, &mut buf)
            .unwrap();
        let decoded = <PgWire<CommandReceiptV1> as FromSql>::from_sql(&strict_dom, &buf).unwrap();
        assert_eq!(decoded.0, receipt);

        // Composite payload with NULL first field (len = -1) must fail closed.
        let mut bad = BytesMut::new();
        bad.put_i32(4);
        bad.put_u32(Type::UUID.oid());
        bad.put_i32(-1);
        assert!(<PgWire<CommandReceiptV1> as FromSql>::from_sql(&strict_dom, &bad).is_err());
    }

    #[test]
    fn enum_and_domain_wire_wrappers_roundtrip_and_reject_invalid_values() {
        let enum_ty = Type::new(
            "work_item_status".into(),
            90006,
            Kind::Enum(vec!["open".into(), "done".into()]),
            "desk".into(),
        );
        assert!(<PgEnumWire<SampleStatus> as ToSql>::accepts(&enum_ty));
        let mut buf = BytesMut::new();
        PgEnumWire(SampleStatus::Done)
            .to_sql_checked(&enum_ty, &mut buf)
            .unwrap();
        assert_eq!(&buf[..], b"done");
        let decoded = <PgEnumWire<SampleStatus> as FromSql>::from_sql(&enum_ty, &buf).unwrap();
        assert_eq!(decoded.0, SampleStatus::Done);
        assert!(<PgEnumWire<SampleStatus> as FromSql>::from_sql(&enum_ty, b"bogus").is_err());

        let dom_ty = Type::new(
            "work_title".into(),
            90007,
            Kind::Domain(Type::TEXT),
            "desk".into(),
        );
        assert!(<PgDomainWire<SampleTitle> as ToSql>::accepts(&dom_ty));
        let mut dbuf = BytesMut::new();
        PgDomainWire(SampleTitle("PG 19".into()))
            .to_sql_checked(&dom_ty, &mut dbuf)
            .unwrap();
        let ddec = <PgDomainWire<SampleTitle> as FromSql>::from_sql(&dom_ty, &dbuf).unwrap();
        assert_eq!(ddec.0, SampleTitle("PG 19".into()));
        assert!(<PgDomainWire<SampleTitle> as FromSql>::from_sql(&dom_ty, b"").is_err());
    }
}
