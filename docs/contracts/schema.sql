--
-- PostgreSQL database dump
--


-- Dumped from database version 17.12
-- Dumped by pg_dump version 17.12

SET statement_timeout = 0;
SET lock_timeout = 0;
SET idle_in_transaction_session_timeout = 0;
SET transaction_timeout = 0;
SET client_encoding = 'UTF8';
SET standard_conforming_strings = on;
SELECT pg_catalog.set_config('search_path', '', false);
SET check_function_bodies = false;
SET xmloption = content;
SET client_min_messages = warning;
SET row_security = off;

--
-- Name: public; Type: SCHEMA; Schema: -; Owner: -
--

CREATE SCHEMA public;


--
-- Name: SCHEMA public; Type: COMMENT; Schema: -; Owner: -
--

COMMENT ON SCHEMA public IS 'standard public schema';


--
-- Name: set_updated_at(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.set_updated_at() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        BEGIN
            NEW.updated_at = CURRENT_TIMESTAMP;
            RETURN NEW;
        END;
        $$;


SET default_tablespace = '';

SET default_table_access_method = heap;

--
-- Name: candles_1m; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.candles_1m (
    "time" timestamp with time zone NOT NULL,
    instrument_id integer NOT NULL,
    open numeric(24,10) NOT NULL,
    high numeric(24,10) NOT NULL,
    low numeric(24,10) NOT NULL,
    close numeric(24,10) NOT NULL,
    volume numeric(30,8) DEFAULT 0 NOT NULL,
    CONSTRAINT chk_candles_1m_close CHECK ((close > (0)::numeric)),
    CONSTRAINT chk_candles_1m_high CHECK ((high > (0)::numeric)),
    CONSTRAINT chk_candles_1m_low CHECK ((low > (0)::numeric)),
    CONSTRAINT chk_candles_1m_open CHECK ((open > (0)::numeric)),
    CONSTRAINT chk_candles_1m_volume CHECK ((volume >= (0)::numeric))
);


--
-- Name: candles_5m; Type: VIEW; Schema: public; Owner: -
--

CREATE VIEW public.candles_5m AS
 SELECT _materialized_hypertable_2."time",
    _materialized_hypertable_2.instrument_id,
    _materialized_hypertable_2.open,
    _materialized_hypertable_2.high,
    _materialized_hypertable_2.low,
    _materialized_hypertable_2.close,
    _materialized_hypertable_2.volume
   FROM _timescaledb_internal._materialized_hypertable_2
  WHERE (_materialized_hypertable_2."time" < COALESCE(_timescaledb_functions.to_timestamp(_timescaledb_functions.cagg_watermark(2)), '-infinity'::timestamp with time zone))
UNION ALL
 SELECT public.time_bucket('00:05:00'::interval, candles_1m."time") AS "time",
    candles_1m.instrument_id,
    public.first(candles_1m.open, candles_1m."time") AS open,
    max(candles_1m.high) AS high,
    min(candles_1m.low) AS low,
    public.last(candles_1m.close, candles_1m."time") AS close,
    sum(candles_1m.volume) AS volume
   FROM public.candles_1m
  WHERE (candles_1m."time" >= COALESCE(_timescaledb_functions.to_timestamp(_timescaledb_functions.cagg_watermark(2)), '-infinity'::timestamp with time zone))
  GROUP BY (public.time_bucket('00:05:00'::interval, candles_1m."time")), candles_1m.instrument_id;


--
-- Name: candles_15m; Type: VIEW; Schema: public; Owner: -
--

CREATE VIEW public.candles_15m AS
 SELECT _materialized_hypertable_3."time",
    _materialized_hypertable_3.instrument_id,
    _materialized_hypertable_3.open,
    _materialized_hypertable_3.high,
    _materialized_hypertable_3.low,
    _materialized_hypertable_3.close,
    _materialized_hypertable_3.volume
   FROM _timescaledb_internal._materialized_hypertable_3
  WHERE (_materialized_hypertable_3."time" < COALESCE(_timescaledb_functions.to_timestamp(_timescaledb_functions.cagg_watermark(3)), '-infinity'::timestamp with time zone))
UNION ALL
 SELECT public.time_bucket('00:15:00'::interval, candles_5m."time") AS "time",
    candles_5m.instrument_id,
    public.first(candles_5m.open, candles_5m."time") AS open,
    max(candles_5m.high) AS high,
    min(candles_5m.low) AS low,
    public.last(candles_5m.close, candles_5m."time") AS close,
    sum(candles_5m.volume) AS volume
   FROM public.candles_5m
  WHERE (candles_5m."time" >= COALESCE(_timescaledb_functions.to_timestamp(_timescaledb_functions.cagg_watermark(3)), '-infinity'::timestamp with time zone))
  GROUP BY (public.time_bucket('00:15:00'::interval, candles_5m."time")), candles_5m.instrument_id;


--
-- Name: candles_1h; Type: VIEW; Schema: public; Owner: -
--

CREATE VIEW public.candles_1h AS
 SELECT _materialized_hypertable_4."time",
    _materialized_hypertable_4.instrument_id,
    _materialized_hypertable_4.open,
    _materialized_hypertable_4.high,
    _materialized_hypertable_4.low,
    _materialized_hypertable_4.close,
    _materialized_hypertable_4.volume
   FROM _timescaledb_internal._materialized_hypertable_4
  WHERE (_materialized_hypertable_4."time" < COALESCE(_timescaledb_functions.to_timestamp(_timescaledb_functions.cagg_watermark(4)), '-infinity'::timestamp with time zone))
UNION ALL
 SELECT public.time_bucket('01:00:00'::interval, candles_15m."time") AS "time",
    candles_15m.instrument_id,
    public.first(candles_15m.open, candles_15m."time") AS open,
    max(candles_15m.high) AS high,
    min(candles_15m.low) AS low,
    public.last(candles_15m.close, candles_15m."time") AS close,
    sum(candles_15m.volume) AS volume
   FROM public.candles_15m
  WHERE (candles_15m."time" >= COALESCE(_timescaledb_functions.to_timestamp(_timescaledb_functions.cagg_watermark(4)), '-infinity'::timestamp with time zone))
  GROUP BY (public.time_bucket('01:00:00'::interval, candles_15m."time")), candles_15m.instrument_id;


--
-- Name: candles_1d; Type: VIEW; Schema: public; Owner: -
--

CREATE VIEW public.candles_1d AS
 SELECT _materialized_hypertable_5."time",
    _materialized_hypertable_5.instrument_id,
    _materialized_hypertable_5.open,
    _materialized_hypertable_5.high,
    _materialized_hypertable_5.low,
    _materialized_hypertable_5.close,
    _materialized_hypertable_5.volume
   FROM _timescaledb_internal._materialized_hypertable_5
  WHERE (_materialized_hypertable_5."time" < COALESCE(_timescaledb_functions.to_timestamp(_timescaledb_functions.cagg_watermark(5)), '-infinity'::timestamp with time zone))
UNION ALL
 SELECT public.time_bucket('1 day'::interval, candles_1h."time") AS "time",
    candles_1h.instrument_id,
    public.first(candles_1h.open, candles_1h."time") AS open,
    max(candles_1h.high) AS high,
    min(candles_1h.low) AS low,
    public.last(candles_1h.close, candles_1h."time") AS close,
    sum(candles_1h.volume) AS volume
   FROM public.candles_1h
  WHERE (candles_1h."time" >= COALESCE(_timescaledb_functions.to_timestamp(_timescaledb_functions.cagg_watermark(5)), '-infinity'::timestamp with time zone))
  GROUP BY (public.time_bucket('1 day'::interval, candles_1h."time")), candles_1h.instrument_id;


--
-- Name: exchange_accounts; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.exchange_accounts (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    user_id bigint NOT NULL,
    exchange_id smallint NOT NULL,
    label character varying(64) NOT NULL,
    is_testnet boolean DEFAULT false NOT NULL,
    is_default boolean DEFAULT false NOT NULL,
    is_active boolean DEFAULT true NOT NULL,
    position_mode character varying(16) DEFAULT 'ONE_WAY'::character varying NOT NULL,
    multi_assets_margin boolean DEFAULT false NOT NULL,
    permissions_verified boolean DEFAULT false NOT NULL,
    can_trade boolean DEFAULT false NOT NULL,
    can_withdraw boolean DEFAULT false NOT NULL,
    last_verified_at timestamp with time zone,
    circuit_breaker_status character varying(16) DEFAULT 'NORMAL'::character varying NOT NULL,
    circuit_breaker_until timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT chk_ea_circuit_breaker_status CHECK (((circuit_breaker_status)::text = ANY ((ARRAY['NORMAL'::character varying, 'LOCKED'::character varying])::text[]))),
    CONSTRAINT chk_ea_non_custodial CHECK ((can_withdraw = false)),
    CONSTRAINT chk_ea_position_mode CHECK (((position_mode)::text = ANY ((ARRAY['ONE_WAY'::character varying, 'HEDGE'::character varying])::text[])))
);


--
-- Name: exchanges; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.exchanges (
    id smallint NOT NULL,
    code character varying(32) NOT NULL,
    name character varying(64) NOT NULL,
    market_type character varying(32) NOT NULL,
    requires_passphrase boolean DEFAULT false NOT NULL,
    is_active boolean DEFAULT true NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    timezone character varying(64) DEFAULT 'UTC'::character varying NOT NULL,
    is_24_7 boolean DEFAULT true NOT NULL
);


--
-- Name: trade_events; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.trade_events (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    user_id bigint NOT NULL,
    exchange_account_id uuid,
    trade_id uuid,
    event_type character varying(64) NOT NULL,
    payload jsonb DEFAULT '{}'::jsonb NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: users; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.users (
    id bigint NOT NULL,
    name character varying(255) NOT NULL,
    email character varying(255),
    email_verified_at timestamp(6) without time zone,
    password character varying(255),
    remember_token character varying(100),
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    is_active boolean DEFAULT true NOT NULL
);


--
-- Name: audit_logs; Type: VIEW; Schema: public; Owner: -
--

CREATE VIEW public.audit_logs AS
 SELECT te.id,
    te.user_id,
    u.name AS user_name,
    u.email AS user_email,
    te.exchange_account_id,
    ea.label AS exchange_account_label,
    e.code AS exchange_code,
    te.trade_id,
    te.event_type,
    te.payload,
    te.created_at
   FROM (((public.trade_events te
     JOIN public.users u ON ((u.id = te.user_id)))
     LEFT JOIN public.exchange_accounts ea ON ((ea.id = te.exchange_account_id)))
     LEFT JOIN public.exchanges e ON ((e.id = ea.exchange_id)));


--
-- Name: cache; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.cache (
    key character varying(255) NOT NULL,
    value text NOT NULL,
    expiration timestamp(6) without time zone NOT NULL
);


--
-- Name: cache_locks; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.cache_locks (
    key character varying(255) NOT NULL,
    owner character varying(255) NOT NULL,
    expiration timestamp(6) without time zone NOT NULL
);


--
-- Name: candles_1w; Type: VIEW; Schema: public; Owner: -
--

CREATE VIEW public.candles_1w AS
 SELECT _materialized_hypertable_10."time",
    _materialized_hypertable_10.instrument_id,
    _materialized_hypertable_10.open,
    _materialized_hypertable_10.high,
    _materialized_hypertable_10.low,
    _materialized_hypertable_10.close,
    _materialized_hypertable_10.volume
   FROM _timescaledb_internal._materialized_hypertable_10
  WHERE (_materialized_hypertable_10."time" < COALESCE(_timescaledb_functions.to_timestamp(_timescaledb_functions.cagg_watermark(10)), '-infinity'::timestamp with time zone))
UNION ALL
 SELECT public.time_bucket('7 days'::interval, candles_1d."time") AS "time",
    candles_1d.instrument_id,
    public.first(candles_1d.open, candles_1d."time") AS open,
    max(candles_1d.high) AS high,
    min(candles_1d.low) AS low,
    public.last(candles_1d.close, candles_1d."time") AS close,
    sum(candles_1d.volume) AS volume
   FROM public.candles_1d
  WHERE (candles_1d."time" >= COALESCE(_timescaledb_functions.to_timestamp(_timescaledb_functions.cagg_watermark(10)), '-infinity'::timestamp with time zone))
  GROUP BY (public.time_bucket('7 days'::interval, candles_1d."time")), candles_1d.instrument_id;


--
-- Name: candles_2h; Type: VIEW; Schema: public; Owner: -
--

CREATE VIEW public.candles_2h AS
 SELECT _materialized_hypertable_8."time",
    _materialized_hypertable_8.instrument_id,
    _materialized_hypertable_8.open,
    _materialized_hypertable_8.high,
    _materialized_hypertable_8.low,
    _materialized_hypertable_8.close,
    _materialized_hypertable_8.volume
   FROM _timescaledb_internal._materialized_hypertable_8
  WHERE (_materialized_hypertable_8."time" < COALESCE(_timescaledb_functions.to_timestamp(_timescaledb_functions.cagg_watermark(8)), '-infinity'::timestamp with time zone))
UNION ALL
 SELECT public.time_bucket('02:00:00'::interval, candles_1h."time") AS "time",
    candles_1h.instrument_id,
    public.first(candles_1h.open, candles_1h."time") AS open,
    max(candles_1h.high) AS high,
    min(candles_1h.low) AS low,
    public.last(candles_1h.close, candles_1h."time") AS close,
    sum(candles_1h.volume) AS volume
   FROM public.candles_1h
  WHERE (candles_1h."time" >= COALESCE(_timescaledb_functions.to_timestamp(_timescaledb_functions.cagg_watermark(8)), '-infinity'::timestamp with time zone))
  GROUP BY (public.time_bucket('02:00:00'::interval, candles_1h."time")), candles_1h.instrument_id;


--
-- Name: candles_30m; Type: VIEW; Schema: public; Owner: -
--

CREATE VIEW public.candles_30m AS
 SELECT _materialized_hypertable_7."time",
    _materialized_hypertable_7.instrument_id,
    _materialized_hypertable_7.open,
    _materialized_hypertable_7.high,
    _materialized_hypertable_7.low,
    _materialized_hypertable_7.close,
    _materialized_hypertable_7.volume
   FROM _timescaledb_internal._materialized_hypertable_7
  WHERE (_materialized_hypertable_7."time" < COALESCE(_timescaledb_functions.to_timestamp(_timescaledb_functions.cagg_watermark(7)), '-infinity'::timestamp with time zone))
UNION ALL
 SELECT public.time_bucket('00:30:00'::interval, candles_15m."time") AS "time",
    candles_15m.instrument_id,
    public.first(candles_15m.open, candles_15m."time") AS open,
    max(candles_15m.high) AS high,
    min(candles_15m.low) AS low,
    public.last(candles_15m.close, candles_15m."time") AS close,
    sum(candles_15m.volume) AS volume
   FROM public.candles_15m
  WHERE (candles_15m."time" >= COALESCE(_timescaledb_functions.to_timestamp(_timescaledb_functions.cagg_watermark(7)), '-infinity'::timestamp with time zone))
  GROUP BY (public.time_bucket('00:30:00'::interval, candles_15m."time")), candles_15m.instrument_id;


--
-- Name: candles_3m; Type: VIEW; Schema: public; Owner: -
--

CREATE VIEW public.candles_3m AS
 SELECT _materialized_hypertable_6."time",
    _materialized_hypertable_6.instrument_id,
    _materialized_hypertable_6.open,
    _materialized_hypertable_6.high,
    _materialized_hypertable_6.low,
    _materialized_hypertable_6.close,
    _materialized_hypertable_6.volume
   FROM _timescaledb_internal._materialized_hypertable_6
  WHERE (_materialized_hypertable_6."time" < COALESCE(_timescaledb_functions.to_timestamp(_timescaledb_functions.cagg_watermark(6)), '-infinity'::timestamp with time zone))
UNION ALL
 SELECT public.time_bucket('00:03:00'::interval, candles_1m."time") AS "time",
    candles_1m.instrument_id,
    public.first(candles_1m.open, candles_1m."time") AS open,
    max(candles_1m.high) AS high,
    min(candles_1m.low) AS low,
    public.last(candles_1m.close, candles_1m."time") AS close,
    sum(candles_1m.volume) AS volume
   FROM public.candles_1m
  WHERE (candles_1m."time" >= COALESCE(_timescaledb_functions.to_timestamp(_timescaledb_functions.cagg_watermark(6)), '-infinity'::timestamp with time zone))
  GROUP BY (public.time_bucket('00:03:00'::interval, candles_1m."time")), candles_1m.instrument_id;


--
-- Name: candles_4h; Type: VIEW; Schema: public; Owner: -
--

CREATE VIEW public.candles_4h AS
 SELECT _materialized_hypertable_9."time",
    _materialized_hypertable_9.instrument_id,
    _materialized_hypertable_9.open,
    _materialized_hypertable_9.high,
    _materialized_hypertable_9.low,
    _materialized_hypertable_9.close,
    _materialized_hypertable_9.volume
   FROM _timescaledb_internal._materialized_hypertable_9
  WHERE (_materialized_hypertable_9."time" < COALESCE(_timescaledb_functions.to_timestamp(_timescaledb_functions.cagg_watermark(9)), '-infinity'::timestamp with time zone))
UNION ALL
 SELECT public.time_bucket('04:00:00'::interval, candles_1h."time") AS "time",
    candles_1h.instrument_id,
    public.first(candles_1h.open, candles_1h."time") AS open,
    max(candles_1h.high) AS high,
    min(candles_1h.low) AS low,
    public.last(candles_1h.close, candles_1h."time") AS close,
    sum(candles_1h.volume) AS volume
   FROM public.candles_1h
  WHERE (candles_1h."time" >= COALESCE(_timescaledb_functions.to_timestamp(_timescaledb_functions.cagg_watermark(9)), '-infinity'::timestamp with time zone))
  GROUP BY (public.time_bucket('04:00:00'::interval, candles_1h."time")), candles_1h.instrument_id;


--
-- Name: chart_drawings; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.chart_drawings (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    user_id bigint NOT NULL,
    layout_id uuid,
    instrument_id integer NOT NULL,
    tool_type character varying(32) NOT NULL,
    points jsonb NOT NULL,
    style jsonb DEFAULT '{}'::jsonb NOT NULL,
    is_locked boolean DEFAULT false NOT NULL,
    is_visible boolean DEFAULT true NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT chk_chart_drawings_tool_type CHECK (((tool_type)::text = ANY ((ARRAY['trendline'::character varying, 'ray'::character varying, 'hline'::character varying, 'vline'::character varying, 'fib_retracement'::character varying, 'rectangle'::character varying, 'long_position'::character varying, 'short_position'::character varying, 'text'::character varying])::text[])))
);


--
-- Name: chart_layouts; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.chart_layouts (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    user_id bigint NOT NULL,
    name character varying(100) NOT NULL,
    instrument_id integer NOT NULL,
    timeframe character varying(8) NOT NULL,
    settings jsonb DEFAULT '{"theme": "obsidian", "logScale": false, "chartType": "candlestick"}'::jsonb NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT chk_chart_layouts_timeframe CHECK (((timeframe)::text = ANY ((ARRAY['1m'::character varying, '3m'::character varying, '5m'::character varying, '15m'::character varying, '30m'::character varying, '1h'::character varying, '2h'::character varying, '4h'::character varying, '1d'::character varying, '1w'::character varying])::text[])))
);


--
-- Name: daily_risk_ledgers; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.daily_risk_ledgers (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    user_id bigint NOT NULL,
    exchange_account_id uuid NOT NULL,
    trade_date date NOT NULL,
    starting_equity numeric(18,8) NOT NULL,
    current_equity numeric(18,8) NOT NULL,
    cumulative_realized_loss numeric(18,8) DEFAULT 0 NOT NULL,
    circuit_breaker_triggered boolean DEFAULT false NOT NULL,
    triggered_at timestamp with time zone,
    reset_at timestamp with time zone,
    reset_reason text,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT chk_daily_risk_ledgers_non_negative CHECK (((starting_equity >= (0)::numeric) AND (current_equity >= (0)::numeric) AND (cumulative_realized_loss >= (0)::numeric)))
);


--
-- Name: exchange_credential_secrets; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.exchange_credential_secrets (
    exchange_account_id uuid NOT NULL,
    api_key_masked character varying(32) NOT NULL,
    encrypted_api_key text NOT NULL,
    encrypted_api_secret text NOT NULL,
    encrypted_passphrase text,
    api_key_iv text NOT NULL,
    api_secret_iv text NOT NULL,
    passphrase_iv text,
    api_key_auth_tag text NOT NULL,
    api_secret_auth_tag text NOT NULL,
    passphrase_auth_tag text,
    key_salt text NOT NULL,
    encryption_version smallint DEFAULT 2 NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT chk_secrets_distinct_ivs CHECK (((api_key_iv <> api_secret_iv) AND ((passphrase_iv IS NULL) OR ((passphrase_iv <> api_key_iv) AND (passphrase_iv <> api_secret_iv))))),
    CONSTRAINT chk_secrets_passphrase_atomic CHECK ((((encrypted_passphrase IS NULL) AND (passphrase_iv IS NULL) AND (passphrase_auth_tag IS NULL)) OR ((encrypted_passphrase IS NOT NULL) AND (passphrase_iv IS NOT NULL) AND (passphrase_auth_tag IS NOT NULL))))
);


--
-- Name: exchanges_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.exchanges ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.exchanges_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: failed_jobs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.failed_jobs (
    id bigint NOT NULL,
    job_id character varying(36) NOT NULL,
    connection character varying(255) NOT NULL,
    queue character varying(255) NOT NULL,
    payload text NOT NULL,
    error text NOT NULL,
    failed_at timestamp(6) without time zone NOT NULL
);


--
-- Name: failed_jobs_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.failed_jobs_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: failed_jobs_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.failed_jobs_id_seq OWNED BY public.failed_jobs.id;


--
-- Name: instrument_aliases; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.instrument_aliases (
    id bigint NOT NULL,
    exchange_id smallint NOT NULL,
    instrument_id integer NOT NULL,
    alias character varying(64) NOT NULL,
    source character varying(32) DEFAULT 'TELEGRAM_PARSER'::character varying NOT NULL,
    is_active boolean DEFAULT true NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT instrument_aliases_source_check CHECK (((source)::text = ANY ((ARRAY['TELEGRAM_PARSER'::character varying, 'EXCHANGE_SYNC'::character varying, 'MANUAL'::character varying])::text[])))
);


--
-- Name: instrument_aliases_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.instrument_aliases ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.instrument_aliases_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: instruments; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.instruments (
    id integer NOT NULL,
    exchange_id smallint NOT NULL,
    ticker character varying(32) NOT NULL,
    name character varying(128) NOT NULL,
    asset_type character varying(24) DEFAULT 'CRYPTO'::character varying NOT NULL,
    base_currency character varying(16) NOT NULL,
    quote_currency character varying(16) NOT NULL,
    price_scale smallint DEFAULT 2 NOT NULL,
    volume_scale smallint DEFAULT 4 NOT NULL,
    is_active boolean DEFAULT true NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    is_streaming boolean DEFAULT false NOT NULL,
    tick_size numeric(24,10),
    step_size numeric(24,10),
    onboard_date timestamp with time zone,
    market_type character varying(16) DEFAULT 'futures'::character varying NOT NULL,
    contract_type character varying(24) DEFAULT 'PERPETUAL'::character varying NOT NULL,
    min_qty numeric(18,8),
    max_qty numeric(24,8),
    min_notional numeric(18,8),
    max_leverage integer DEFAULT 125 NOT NULL,
    CONSTRAINT chk_instruments_max_ge_min_qty CHECK (((max_qty IS NULL) OR (min_qty IS NULL) OR (max_qty >= min_qty))),
    CONSTRAINT chk_instruments_price_scale CHECK ((price_scale >= 0)),
    CONSTRAINT chk_instruments_volume_scale CHECK ((volume_scale >= 0)),
    CONSTRAINT instruments_market_type_check CHECK (((market_type)::text = ANY ((ARRAY['spot'::character varying, 'futures'::character varying])::text[]))),
    CONSTRAINT instruments_max_leverage_check CHECK ((max_leverage >= 1)),
    CONSTRAINT instruments_max_qty_check CHECK (((max_qty IS NULL) OR (max_qty > (0)::numeric))),
    CONSTRAINT instruments_min_notional_check CHECK (((min_notional IS NULL) OR (min_notional >= (0)::numeric))),
    CONSTRAINT instruments_min_qty_check CHECK (((min_qty IS NULL) OR (min_qty > (0)::numeric)))
);


--
-- Name: instruments_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.instruments ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.instruments_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: job_batch_jobs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.job_batch_jobs (
    batch_id character varying(36) NOT NULL,
    job_id character varying(36) NOT NULL,
    status character varying(16) NOT NULL
);


--
-- Name: job_batches; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.job_batches (
    id character varying(36) NOT NULL,
    name character varying(255),
    total_jobs integer NOT NULL,
    pending_jobs integer NOT NULL,
    failed_jobs integer NOT NULL,
    options text NOT NULL,
    created_at timestamp(6) without time zone NOT NULL,
    cancelled_at timestamp(6) without time zone,
    finished_at timestamp(6) without time zone
);


--
-- Name: jobs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.jobs (
    id bigint NOT NULL,
    queue character varying(255) NOT NULL,
    payload text NOT NULL,
    attempts integer DEFAULT 0 NOT NULL,
    reserved_at timestamp(6) without time zone,
    available_at timestamp(6) without time zone NOT NULL,
    created_at timestamp(6) without time zone NOT NULL
);


--
-- Name: jobs_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.jobs_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: jobs_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.jobs_id_seq OWNED BY public.jobs.id;


--
-- Name: layout_indicators; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.layout_indicators (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    layout_id uuid NOT NULL,
    user_id bigint NOT NULL,
    indicator_type character varying(16) NOT NULL,
    pane_index smallint DEFAULT 0 NOT NULL,
    params jsonb DEFAULT '{}'::jsonb NOT NULL,
    style jsonb DEFAULT '{}'::jsonb NOT NULL,
    sort_order smallint DEFAULT 0 NOT NULL,
    is_visible boolean DEFAULT true NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT chk_layout_indicators_pane_index CHECK ((pane_index >= 0)),
    CONSTRAINT chk_layout_indicators_type CHECK (((indicator_type)::text = ANY ((ARRAY['EMA'::character varying, 'SMA'::character varying, 'RSI'::character varying, 'MACD'::character varying, 'BB'::character varying, 'VWAP'::character varying, 'ATR'::character varying, 'STOCH'::character varying, 'SUPERTREND'::character varying])::text[])))
);


--
-- Name: market_data_issues; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.market_data_issues (
    id bigint NOT NULL,
    instrument_id integer NOT NULL,
    tf character varying(8) NOT NULL,
    issue_type character varying(30) NOT NULL,
    start_time timestamp with time zone,
    end_time timestamp with time zone,
    detail text,
    resolved_at timestamp with time zone,
    detected_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT chk_market_data_issues_window CHECK (((end_time IS NULL) OR (start_time IS NULL) OR (end_time >= start_time)))
);


--
-- Name: market_data_issues_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.market_data_issues ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.market_data_issues_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: market_funding_rates; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.market_funding_rates (
    instrument_id integer NOT NULL,
    funding_time timestamp with time zone NOT NULL,
    funding_rate numeric(12,8) NOT NULL,
    mark_price numeric(18,8) NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT market_funding_rates_mark_price_check CHECK ((mark_price > (0)::numeric))
);


--
-- Name: market_open_interest; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.market_open_interest (
    instrument_id integer NOT NULL,
    sampled_at timestamp with time zone NOT NULL,
    sum_open_interest numeric(24,8) NOT NULL,
    sum_open_interest_val numeric(28,8) NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT market_open_interest_sum_open_interest_check CHECK ((sum_open_interest >= (0)::numeric)),
    CONSTRAINT market_open_interest_sum_open_interest_val_check CHECK ((sum_open_interest_val >= (0)::numeric))
);


--
-- Name: migrations; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.migrations (
    id integer NOT NULL,
    migration character varying(255) NOT NULL,
    batch integer NOT NULL
);


--
-- Name: migrations_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.migrations_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: migrations_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.migrations_id_seq OWNED BY public.migrations.id;


--
-- Name: order_fills; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.order_fills (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    order_id uuid NOT NULL,
    trade_id uuid NOT NULL,
    exchange_trade_id character varying(64) NOT NULL,
    price numeric(18,8) NOT NULL,
    quantity numeric(18,8) NOT NULL,
    quote_qty numeric(24,8) NOT NULL,
    commission numeric(18,8) DEFAULT 0 NOT NULL,
    commission_asset character varying(16) NOT NULL,
    commission_usdt numeric(18,8) DEFAULT 0 NOT NULL,
    realized_pnl numeric(18,8) DEFAULT 0 NOT NULL,
    is_maker boolean DEFAULT false NOT NULL,
    filled_at timestamp with time zone NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT order_fills_price_check CHECK ((price > (0)::numeric)),
    CONSTRAINT order_fills_quantity_check CHECK ((quantity > (0)::numeric)),
    CONSTRAINT order_fills_quote_qty_check CHECK ((quote_qty >= (0)::numeric))
);


--
-- Name: orders; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.orders (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    trade_id uuid NOT NULL,
    user_id bigint NOT NULL,
    target_id uuid,
    parent_algo_order_id uuid,
    order_category character varying(24) DEFAULT 'REGULAR'::character varying NOT NULL,
    exchange_order_id character varying(64),
    exchange_algo_id character varying(64),
    client_order_id character varying(64) NOT NULL,
    order_type character varying(32) NOT NULL,
    purpose character varying(24) NOT NULL,
    side character varying(8) NOT NULL,
    position_side character varying(8) DEFAULT 'BOTH'::character varying NOT NULL,
    working_type character varying(24) DEFAULT 'MARK_PRICE'::character varying,
    price numeric(18,8),
    trigger_price numeric(18,8),
    activate_price numeric(18,8),
    callback_rate numeric(6,2),
    quantity numeric(18,8) NOT NULL,
    executed_quantity numeric(18,8) DEFAULT 0 NOT NULL,
    avg_fill_price numeric(18,8),
    status character varying(24) DEFAULT 'NEW'::character varying NOT NULL,
    reduce_only boolean DEFAULT false NOT NULL,
    close_position boolean DEFAULT false NOT NULL,
    raw_exchange_response jsonb DEFAULT '{}'::jsonb NOT NULL,
    executed_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT chk_orders_category_type CHECK (((((order_category)::text = 'REGULAR'::text) AND ((order_type)::text = ANY ((ARRAY['MARKET'::character varying, 'LIMIT'::character varying])::text[]))) OR (((order_category)::text = 'ALGO_CONDITIONAL'::text) AND ((order_type)::text = ANY ((ARRAY['STOP'::character varying, 'STOP_MARKET'::character varying, 'TAKE_PROFIT'::character varying, 'TAKE_PROFIT_MARKET'::character varying, 'TRAILING_STOP_MARKET'::character varying])::text[]))))),
    CONSTRAINT chk_orders_target_purpose CHECK (((((purpose)::text = 'TP_EXIT'::text) AND (target_id IS NOT NULL)) OR ((purpose)::text <> 'TP_EXIT'::text))),
    CONSTRAINT orders_executed_quantity_check CHECK ((executed_quantity >= (0)::numeric)),
    CONSTRAINT orders_order_category_check CHECK (((order_category)::text = ANY ((ARRAY['REGULAR'::character varying, 'ALGO_CONDITIONAL'::character varying])::text[]))),
    CONSTRAINT orders_order_type_check CHECK (((order_type)::text = ANY ((ARRAY['MARKET'::character varying, 'LIMIT'::character varying, 'STOP'::character varying, 'STOP_MARKET'::character varying, 'TAKE_PROFIT'::character varying, 'TAKE_PROFIT_MARKET'::character varying, 'TRAILING_STOP_MARKET'::character varying])::text[]))),
    CONSTRAINT orders_position_side_check CHECK (((position_side)::text = ANY ((ARRAY['BOTH'::character varying, 'LONG'::character varying, 'SHORT'::character varying])::text[]))),
    CONSTRAINT orders_purpose_check CHECK (((purpose)::text = ANY ((ARRAY['ENTRY'::character varying, 'TP_EXIT'::character varying, 'SL'::character varying, 'BEP_SL'::character varying, 'TRAILING_SL'::character varying, 'MANUAL_EXIT'::character varying, 'EMERGENCY_FLATTEN'::character varying])::text[]))),
    CONSTRAINT orders_quantity_check CHECK ((quantity > (0)::numeric)),
    CONSTRAINT orders_side_check CHECK (((side)::text = ANY ((ARRAY['BUY'::character varying, 'SELL'::character varying])::text[]))),
    CONSTRAINT orders_status_check CHECK (((status)::text = ANY ((ARRAY['NEW'::character varying, 'PARTIALLY_FILLED'::character varying, 'FILLED'::character varying, 'CANCELED'::character varying, 'EXPIRED'::character varying, 'REJECTED'::character varying, 'TRIGGERED'::character varying])::text[]))),
    CONSTRAINT orders_working_type_check CHECK (((working_type)::text = ANY ((ARRAY['MARK_PRICE'::character varying, 'CONTRACT_PRICE'::character varying])::text[])))
);


--
-- Name: price_alerts; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.price_alerts (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    user_id bigint NOT NULL,
    instrument_id integer NOT NULL,
    condition character varying(24) NOT NULL,
    target_price numeric(24,10) NOT NULL,
    message character varying(240) DEFAULT ''::character varying NOT NULL,
    is_active boolean DEFAULT true NOT NULL,
    is_repeating boolean DEFAULT false NOT NULL,
    notify_telegram boolean DEFAULT true NOT NULL,
    triggered_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT chk_price_alerts_condition CHECK (((condition)::text = ANY ((ARRAY['crossing_up'::character varying, 'crossing_down'::character varying, 'crossing'::character varying])::text[])))
);


--
-- Name: sessions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.sessions (
    id character varying(255) NOT NULL,
    user_id bigint,
    ip_address character varying(45),
    user_agent text,
    payload text NOT NULL,
    last_activity timestamp(6) without time zone NOT NULL
);


--
-- Name: signal_targets; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.signal_targets (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    signal_id uuid NOT NULL,
    target_index smallint NOT NULL,
    target_price numeric(18,8) NOT NULL,
    allocation_pct numeric(5,2) NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT signal_targets_allocation_pct_check CHECK (((allocation_pct > (0)::numeric) AND (allocation_pct <= 100.00))),
    CONSTRAINT signal_targets_target_index_check CHECK ((target_index >= 1)),
    CONSTRAINT signal_targets_target_price_check CHECK ((target_price > (0)::numeric))
);


--
-- Name: signals; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.signals (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    user_id bigint NOT NULL,
    exchange_id smallint NOT NULL,
    instrument_id integer,
    raw_symbol character varying(32) NOT NULL,
    raw_message text NOT NULL,
    channel_source character varying(128),
    side character varying(16) NOT NULL,
    entry_min numeric(18,8),
    entry_max numeric(18,8),
    entry_target numeric(18,8) NOT NULL,
    stop_loss numeric(18,8) NOT NULL,
    leverage integer NOT NULL,
    confidence_score integer DEFAULT 0 NOT NULL,
    validation_status character varying(16) NOT NULL,
    rejection_reason text,
    live_price_at_parse numeric(18,8),
    price_deviation_pct numeric(8,4),
    proposed_order_type character varying(16) NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT chk_signals_entry_range CHECK (((entry_min IS NULL) OR (entry_max IS NULL) OR (entry_min <= entry_max))),
    CONSTRAINT chk_signals_prices_pos CHECK ((((entry_min IS NULL) OR (entry_min > (0)::numeric)) AND ((entry_max IS NULL) OR (entry_max > (0)::numeric)) AND ((live_price_at_parse IS NULL) OR (live_price_at_parse > (0)::numeric)))),
    CONSTRAINT chk_signals_rejection_reason CHECK (((((validation_status)::text = 'VALID'::text) AND (rejection_reason IS NULL)) OR (((validation_status)::text = 'REJECTED'::text) AND (rejection_reason IS NOT NULL)))),
    CONSTRAINT chk_signals_valid_instrument CHECK ((((validation_status)::text = 'REJECTED'::text) OR (instrument_id IS NOT NULL))),
    CONSTRAINT signals_confidence_score_check CHECK (((confidence_score >= 0) AND (confidence_score <= 100))),
    CONSTRAINT signals_entry_target_check CHECK ((entry_target > (0)::numeric)),
    CONSTRAINT signals_leverage_check CHECK (((leverage >= 1) AND (leverage <= 125))),
    CONSTRAINT signals_proposed_order_type_check CHECK (((proposed_order_type)::text = ANY ((ARRAY['MARKET'::character varying, 'LIMIT'::character varying])::text[]))),
    CONSTRAINT signals_side_check CHECK (((side)::text = ANY ((ARRAY['LONG'::character varying, 'SHORT'::character varying])::text[]))),
    CONSTRAINT signals_stop_loss_check CHECK ((stop_loss > (0)::numeric)),
    CONSTRAINT signals_validation_status_check CHECK (((validation_status)::text = ANY ((ARRAY['VALID'::character varying, 'REJECTED'::character varying])::text[])))
);


--
-- Name: trade_targets; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.trade_targets (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    trade_id uuid NOT NULL,
    target_index smallint NOT NULL,
    target_price numeric(18,8) NOT NULL,
    allocation_pct numeric(5,2) NOT NULL,
    planned_qty numeric(18,8) DEFAULT 0 NOT NULL,
    executed_qty numeric(18,8) DEFAULT 0 NOT NULL,
    avg_fill_price numeric(18,8),
    status character varying(24) DEFAULT 'PENDING'::character varying NOT NULL,
    sl_action_on_hit character varying(24) DEFAULT 'NONE'::character varying NOT NULL,
    hit_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT trade_targets_allocation_pct_check CHECK (((allocation_pct > (0)::numeric) AND (allocation_pct <= 100.00))),
    CONSTRAINT trade_targets_executed_qty_check CHECK ((executed_qty >= (0)::numeric)),
    CONSTRAINT trade_targets_planned_qty_check CHECK ((planned_qty >= (0)::numeric)),
    CONSTRAINT trade_targets_sl_action_on_hit_check CHECK (((sl_action_on_hit)::text = ANY ((ARRAY['NONE'::character varying, 'MOVE_BEP'::character varying, 'MOVE_TRAILING'::character varying])::text[]))),
    CONSTRAINT trade_targets_status_check CHECK (((status)::text = ANY ((ARRAY['PENDING'::character varying, 'ORDER_PLACED'::character varying, 'PARTIALLY_HIT'::character varying, 'HIT'::character varying, 'CANCELED'::character varying])::text[]))),
    CONSTRAINT trade_targets_target_index_check CHECK ((target_index >= 1)),
    CONSTRAINT trade_targets_target_price_check CHECK ((target_price > (0)::numeric))
);


--
-- Name: trades; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.trades (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    user_id bigint NOT NULL,
    signal_id uuid NOT NULL,
    exchange_account_id uuid NOT NULL,
    instrument_id integer NOT NULL,
    side character varying(16) NOT NULL,
    position_mode character varying(16) DEFAULT 'ONE_WAY'::character varying NOT NULL,
    margin_mode character varying(16) DEFAULT 'CROSSED'::character varying NOT NULL,
    leverage integer DEFAULT 10 NOT NULL,
    status character varying(32) DEFAULT 'PENDING_APPROVAL'::character varying NOT NULL,
    planned_entry numeric(18,8) NOT NULL,
    executed_entry numeric(18,8),
    stop_loss numeric(18,8) NOT NULL,
    current_stop_loss numeric(18,8) NOT NULL,
    lot_size numeric(18,8) DEFAULT 0 NOT NULL,
    remaining_qty numeric(18,8) DEFAULT 0 NOT NULL,
    initial_margin numeric(18,8) DEFAULT 0 NOT NULL,
    risk_amount_usdt numeric(18,8) DEFAULT 0 NOT NULL,
    risk_pct_snapshot numeric(5,2) NOT NULL,
    realized_pnl numeric(18,8) DEFAULT 0 NOT NULL,
    total_fee_usdt numeric(18,8) DEFAULT 0 NOT NULL,
    net_roi_pct numeric(8,4) DEFAULT 0 NOT NULL,
    exit_reason character varying(32),
    approval_expires_at timestamp with time zone NOT NULL,
    opened_at timestamp with time zone,
    closed_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT chk_trades_closed_after_opened CHECK (((closed_at IS NULL) OR (opened_at IS NULL) OR (closed_at >= opened_at))),
    CONSTRAINT chk_trades_remaining_le_lot CHECK ((remaining_qty <= lot_size)),
    CONSTRAINT trades_current_stop_loss_check CHECK ((current_stop_loss > (0)::numeric)),
    CONSTRAINT trades_exit_reason_check CHECK (((exit_reason)::text = ANY ((ARRAY['ALL_TARGETS_HIT'::character varying, 'STOP_LOSS'::character varying, 'BEP_STOP_LOSS'::character varying, 'TRAILING_STOP_LOSS'::character varying, 'MANUAL_CLOSE'::character varying, 'CIRCUIT_BREAKER'::character varying, 'FOMO_ABORT'::character varying, 'APPROVAL_EXPIRED'::character varying, 'SL_PLACEMENT_FLATTEN'::character varying, 'USER_REJECTED'::character varying, 'EXECUTION_ERROR'::character varying])::text[]))),
    CONSTRAINT trades_initial_margin_check CHECK ((initial_margin >= (0)::numeric)),
    CONSTRAINT trades_leverage_check CHECK (((leverage >= 1) AND (leverage <= 125))),
    CONSTRAINT trades_lot_size_check CHECK ((lot_size >= (0)::numeric)),
    CONSTRAINT trades_margin_mode_check CHECK (((margin_mode)::text = ANY ((ARRAY['CROSSED'::character varying, 'ISOLATED'::character varying])::text[]))),
    CONSTRAINT trades_planned_entry_check CHECK ((planned_entry > (0)::numeric)),
    CONSTRAINT trades_position_mode_check CHECK (((position_mode)::text = ANY ((ARRAY['ONE_WAY'::character varying, 'HEDGE'::character varying])::text[]))),
    CONSTRAINT trades_remaining_qty_check CHECK ((remaining_qty >= (0)::numeric)),
    CONSTRAINT trades_risk_amount_usdt_check CHECK ((risk_amount_usdt >= (0)::numeric)),
    CONSTRAINT trades_risk_pct_snapshot_check CHECK (((risk_pct_snapshot > (0)::numeric) AND (risk_pct_snapshot <= 10.00))),
    CONSTRAINT trades_side_check CHECK (((side)::text = ANY ((ARRAY['LONG'::character varying, 'SHORT'::character varying])::text[]))),
    CONSTRAINT trades_status_check CHECK (((status)::text = ANY ((ARRAY['PENDING_APPROVAL'::character varying, 'EXPIRED'::character varying, 'REJECTED'::character varying, 'ABORTED_FOMO'::character varying, 'APPROVED'::character varying, 'EXECUTING'::character varying, 'WAITING_ENTRY'::character varying, 'OPEN'::character varying, 'PARTIALLY_CLOSED'::character varying, 'SL_HIT'::character varying, 'CLOSED'::character varying, 'FAILED'::character varying])::text[]))),
    CONSTRAINT trades_stop_loss_check CHECK ((stop_loss > (0)::numeric))
);


--
-- Name: user_telegram_identities; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.user_telegram_identities (
    user_id bigint NOT NULL,
    telegram_user_id bigint NOT NULL,
    telegram_chat_id bigint NOT NULL,
    telegram_username character varying(64),
    is_active boolean DEFAULT true NOT NULL,
    linked_at timestamp with time zone DEFAULT now() NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT chk_user_telegram_identities_telegram_user_id CHECK ((telegram_user_id > 0))
);


--
-- Name: user_trading_profiles; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.user_trading_profiles (
    user_id bigint NOT NULL,
    risk_per_trade_pct numeric(5,2) DEFAULT 2.00 NOT NULL,
    risk_sizing_mode character varying(16) DEFAULT 'PERCENT'::character varying NOT NULL,
    risk_balance_step numeric(18,2),
    daily_loss_limit_pct numeric(5,2) DEFAULT 5.00 NOT NULL,
    default_leverage integer DEFAULT 10 NOT NULL,
    max_concurrent_trades integer DEFAULT 3 NOT NULL,
    max_fomo_deviation_pct numeric(5,2) DEFAULT 1.50 NOT NULL,
    default_tp_allocations jsonb DEFAULT '[50.00, 30.00, 20.00]'::jsonb NOT NULL,
    is_bot_paused boolean DEFAULT false NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT chk_utp_daily_loss_limit_pct CHECK (((daily_loss_limit_pct >= 0.50) AND (daily_loss_limit_pct <= 50.00))),
    CONSTRAINT chk_utp_default_leverage CHECK (((default_leverage >= 1) AND (default_leverage <= 125))),
    CONSTRAINT chk_utp_max_concurrent_trades CHECK (((max_concurrent_trades >= 1) AND (max_concurrent_trades <= 20))),
    CONSTRAINT chk_utp_max_fomo_deviation_pct CHECK (((max_fomo_deviation_pct >= 0.10) AND (max_fomo_deviation_pct <= 5.00))),
    CONSTRAINT chk_utp_risk_balance_step CHECK (((risk_balance_step IS NULL) OR ((risk_balance_step >= 1.00) AND (risk_balance_step <= 1000000.00)))),
    CONSTRAINT chk_utp_risk_lt_daily_loss CHECK ((risk_per_trade_pct < daily_loss_limit_pct)),
    CONSTRAINT chk_utp_risk_per_trade_pct CHECK (((risk_per_trade_pct >= 0.10) AND (risk_per_trade_pct <= 10.00))),
    CONSTRAINT chk_utp_risk_sizing_mode CHECK (((risk_sizing_mode)::text = ANY ((ARRAY['PERCENT'::character varying, 'STEP'::character varying])::text[]))),
    CONSTRAINT chk_utp_step_required CHECK ((((risk_sizing_mode)::text <> 'STEP'::text) OR (risk_balance_step IS NOT NULL)))
);


--
-- Name: users_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.users_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: users_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.users_id_seq OWNED BY public.users.id;


--
-- Name: watchlist_items; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.watchlist_items (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    watchlist_id uuid NOT NULL,
    instrument_id integer NOT NULL,
    sort_order integer DEFAULT 0 NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: watchlists; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.watchlists (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    user_id bigint NOT NULL,
    name character varying(80) NOT NULL,
    color character varying(20) DEFAULT 'violet'::character varying NOT NULL,
    is_default boolean DEFAULT false NOT NULL,
    sort_order smallint DEFAULT 0 NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: failed_jobs id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.failed_jobs ALTER COLUMN id SET DEFAULT nextval('public.failed_jobs_id_seq'::regclass);


--
-- Name: jobs id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.jobs ALTER COLUMN id SET DEFAULT nextval('public.jobs_id_seq'::regclass);


--
-- Name: migrations id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.migrations ALTER COLUMN id SET DEFAULT nextval('public.migrations_id_seq'::regclass);


--
-- Name: users id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.users ALTER COLUMN id SET DEFAULT nextval('public.users_id_seq'::regclass);


--
-- Name: cache_locks cache_locks_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.cache_locks
    ADD CONSTRAINT cache_locks_pkey PRIMARY KEY (key);


--
-- Name: cache cache_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.cache
    ADD CONSTRAINT cache_pkey PRIMARY KEY (key);


--
-- Name: candles_1m candles_1m_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.candles_1m
    ADD CONSTRAINT candles_1m_pkey PRIMARY KEY (instrument_id, "time");


--
-- Name: chart_drawings chart_drawings_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.chart_drawings
    ADD CONSTRAINT chart_drawings_pkey PRIMARY KEY (id);


--
-- Name: chart_layouts chart_layouts_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.chart_layouts
    ADD CONSTRAINT chart_layouts_pkey PRIMARY KEY (id);


--
-- Name: daily_risk_ledgers daily_risk_ledgers_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.daily_risk_ledgers
    ADD CONSTRAINT daily_risk_ledgers_pkey PRIMARY KEY (id);


--
-- Name: exchange_accounts exchange_accounts_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.exchange_accounts
    ADD CONSTRAINT exchange_accounts_pkey PRIMARY KEY (id);


--
-- Name: exchange_credential_secrets exchange_credential_secrets_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.exchange_credential_secrets
    ADD CONSTRAINT exchange_credential_secrets_pkey PRIMARY KEY (exchange_account_id);


--
-- Name: exchanges exchanges_code_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.exchanges
    ADD CONSTRAINT exchanges_code_key UNIQUE (code);


--
-- Name: exchanges exchanges_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.exchanges
    ADD CONSTRAINT exchanges_pkey PRIMARY KEY (id);


--
-- Name: failed_jobs failed_jobs_job_id_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.failed_jobs
    ADD CONSTRAINT failed_jobs_job_id_unique UNIQUE (job_id);


--
-- Name: failed_jobs failed_jobs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.failed_jobs
    ADD CONSTRAINT failed_jobs_pkey PRIMARY KEY (id);


--
-- Name: instrument_aliases instrument_aliases_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.instrument_aliases
    ADD CONSTRAINT instrument_aliases_pkey PRIMARY KEY (id);


--
-- Name: instruments instruments_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.instruments
    ADD CONSTRAINT instruments_pkey PRIMARY KEY (id);


--
-- Name: job_batch_jobs job_batch_jobs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.job_batch_jobs
    ADD CONSTRAINT job_batch_jobs_pkey PRIMARY KEY (batch_id, job_id);


--
-- Name: job_batches job_batches_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.job_batches
    ADD CONSTRAINT job_batches_pkey PRIMARY KEY (id);


--
-- Name: jobs jobs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.jobs
    ADD CONSTRAINT jobs_pkey PRIMARY KEY (id);


--
-- Name: layout_indicators layout_indicators_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.layout_indicators
    ADD CONSTRAINT layout_indicators_pkey PRIMARY KEY (id);


--
-- Name: market_data_issues market_data_issues_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.market_data_issues
    ADD CONSTRAINT market_data_issues_pkey PRIMARY KEY (id);


--
-- Name: market_funding_rates market_funding_rates_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.market_funding_rates
    ADD CONSTRAINT market_funding_rates_pkey PRIMARY KEY (instrument_id, funding_time);


--
-- Name: market_open_interest market_open_interest_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.market_open_interest
    ADD CONSTRAINT market_open_interest_pkey PRIMARY KEY (instrument_id, sampled_at);


--
-- Name: migrations migrations_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.migrations
    ADD CONSTRAINT migrations_pkey PRIMARY KEY (id);


--
-- Name: order_fills order_fills_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.order_fills
    ADD CONSTRAINT order_fills_pkey PRIMARY KEY (id);


--
-- Name: orders orders_client_order_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.orders
    ADD CONSTRAINT orders_client_order_id_key UNIQUE (client_order_id);


--
-- Name: orders orders_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.orders
    ADD CONSTRAINT orders_pkey PRIMARY KEY (id);


--
-- Name: price_alerts price_alerts_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.price_alerts
    ADD CONSTRAINT price_alerts_pkey PRIMARY KEY (id);


--
-- Name: sessions sessions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sessions
    ADD CONSTRAINT sessions_pkey PRIMARY KEY (id);


--
-- Name: signal_targets signal_targets_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.signal_targets
    ADD CONSTRAINT signal_targets_pkey PRIMARY KEY (id);


--
-- Name: signals signals_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.signals
    ADD CONSTRAINT signals_pkey PRIMARY KEY (id);


--
-- Name: trade_events trade_events_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.trade_events
    ADD CONSTRAINT trade_events_pkey PRIMARY KEY (id);


--
-- Name: trade_targets trade_targets_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.trade_targets
    ADD CONSTRAINT trade_targets_pkey PRIMARY KEY (id);


--
-- Name: trades trades_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.trades
    ADD CONSTRAINT trades_pkey PRIMARY KEY (id);


--
-- Name: chart_layouts uq_chart_layouts_id_user; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.chart_layouts
    ADD CONSTRAINT uq_chart_layouts_id_user UNIQUE (id, user_id);


--
-- Name: daily_risk_ledgers uq_daily_risk_ledgers_acct_date; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.daily_risk_ledgers
    ADD CONSTRAINT uq_daily_risk_ledgers_acct_date UNIQUE (exchange_account_id, trade_date);


--
-- Name: exchange_accounts uq_exchange_accounts_id_user; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.exchange_accounts
    ADD CONSTRAINT uq_exchange_accounts_id_user UNIQUE (id, user_id);


--
-- Name: instrument_aliases uq_instrument_aliases_exchange_alias; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.instrument_aliases
    ADD CONSTRAINT uq_instrument_aliases_exchange_alias UNIQUE (exchange_id, alias);


--
-- Name: instruments uq_instruments_exchange_ticker; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.instruments
    ADD CONSTRAINT uq_instruments_exchange_ticker UNIQUE (exchange_id, ticker);


--
-- Name: order_fills uq_order_fills_order_ex_trade; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.order_fills
    ADD CONSTRAINT uq_order_fills_order_ex_trade UNIQUE (order_id, exchange_trade_id);


--
-- Name: orders uq_orders_id_trade; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.orders
    ADD CONSTRAINT uq_orders_id_trade UNIQUE (id, trade_id);


--
-- Name: signal_targets uq_signal_targets_signal_idx; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.signal_targets
    ADD CONSTRAINT uq_signal_targets_signal_idx UNIQUE (signal_id, target_index);


--
-- Name: signals uq_signals_id_user; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.signals
    ADD CONSTRAINT uq_signals_id_user UNIQUE (id, user_id);


--
-- Name: trade_targets uq_trade_targets_id_trade; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.trade_targets
    ADD CONSTRAINT uq_trade_targets_id_trade UNIQUE (id, trade_id);


--
-- Name: trade_targets uq_trade_targets_trade_idx; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.trade_targets
    ADD CONSTRAINT uq_trade_targets_trade_idx UNIQUE (trade_id, target_index);


--
-- Name: trades uq_trades_id_user; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.trades
    ADD CONSTRAINT uq_trades_id_user UNIQUE (id, user_id);


--
-- Name: trades uq_trades_signal_id; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.trades
    ADD CONSTRAINT uq_trades_signal_id UNIQUE (signal_id);


--
-- Name: watchlist_items uq_watchlist_items_watchlist_instrument; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.watchlist_items
    ADD CONSTRAINT uq_watchlist_items_watchlist_instrument UNIQUE (watchlist_id, instrument_id);


--
-- Name: user_telegram_identities user_telegram_identities_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_telegram_identities
    ADD CONSTRAINT user_telegram_identities_pkey PRIMARY KEY (user_id);


--
-- Name: user_telegram_identities user_telegram_identities_telegram_user_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_telegram_identities
    ADD CONSTRAINT user_telegram_identities_telegram_user_id_key UNIQUE (telegram_user_id);


--
-- Name: user_trading_profiles user_trading_profiles_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_trading_profiles
    ADD CONSTRAINT user_trading_profiles_pkey PRIMARY KEY (user_id);


--
-- Name: users users_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.users
    ADD CONSTRAINT users_pkey PRIMARY KEY (id);


--
-- Name: watchlist_items watchlist_items_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.watchlist_items
    ADD CONSTRAINT watchlist_items_pkey PRIMARY KEY (id);


--
-- Name: watchlists watchlists_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.watchlists
    ADD CONSTRAINT watchlists_pkey PRIMARY KEY (id);


--
-- Name: cache_expiration_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX cache_expiration_index ON public.cache USING btree (expiration);


--
-- Name: cache_locks_expiration_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX cache_locks_expiration_index ON public.cache_locks USING btree (expiration);


--
-- Name: candles_1m_time_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX candles_1m_time_idx ON public.candles_1m USING btree ("time" DESC);


--
-- Name: failed_jobs_connection_queue_failed_at_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX failed_jobs_connection_queue_failed_at_index ON public.failed_jobs USING btree (connection, queue, failed_at);


--
-- Name: idx_chart_drawings_layout_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_chart_drawings_layout_id ON public.chart_drawings USING btree (layout_id);


--
-- Name: idx_chart_drawings_user_instrument; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_chart_drawings_user_instrument ON public.chart_drawings USING btree (user_id, instrument_id);


--
-- Name: idx_chart_layouts_instrument_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_chart_layouts_instrument_id ON public.chart_layouts USING btree (instrument_id);


--
-- Name: idx_chart_layouts_user_updated; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_chart_layouts_user_updated ON public.chart_layouts USING btree (user_id, updated_at DESC);


--
-- Name: idx_daily_risk_ledgers_user_date; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_daily_risk_ledgers_user_date ON public.daily_risk_ledgers USING btree (user_id, trade_date DESC);


--
-- Name: idx_exchange_accounts_cb_locked; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_exchange_accounts_cb_locked ON public.exchange_accounts USING btree (user_id) WHERE ((circuit_breaker_status)::text = 'LOCKED'::text);


--
-- Name: idx_exchange_accounts_exchange_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_exchange_accounts_exchange_id ON public.exchange_accounts USING btree (exchange_id);


--
-- Name: idx_exchange_accounts_user_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_exchange_accounts_user_id ON public.exchange_accounts USING btree (user_id);


--
-- Name: idx_instrument_aliases_exchange_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_instrument_aliases_exchange_id ON public.instrument_aliases USING btree (exchange_id);


--
-- Name: idx_instrument_aliases_instrument_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_instrument_aliases_instrument_id ON public.instrument_aliases USING btree (instrument_id);


--
-- Name: idx_instruments_active_ticker; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_instruments_active_ticker ON public.instruments USING btree (exchange_id, ticker) WHERE (is_active = true);


--
-- Name: idx_instruments_streaming; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_instruments_streaming ON public.instruments USING btree (exchange_id, id) WHERE ((is_active = true) AND (is_streaming = true));


--
-- Name: idx_layout_indicators_layout_order; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_layout_indicators_layout_order ON public.layout_indicators USING btree (layout_id, pane_index, sort_order, created_at);


--
-- Name: idx_market_data_issues_instrument_detected; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_market_data_issues_instrument_detected ON public.market_data_issues USING btree (instrument_id, detected_at DESC);


--
-- Name: idx_market_funding_rates_lookup; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_market_funding_rates_lookup ON public.market_funding_rates USING btree (instrument_id, funding_time DESC);


--
-- Name: idx_market_open_interest_lookup; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_market_open_interest_lookup ON public.market_open_interest USING btree (instrument_id, sampled_at DESC);


--
-- Name: idx_order_fills_order_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_order_fills_order_id ON public.order_fills USING btree (order_id);


--
-- Name: idx_order_fills_trade_filled; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_order_fills_trade_filled ON public.order_fills USING btree (trade_id, filled_at DESC);


--
-- Name: idx_orders_exchange_algo_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_orders_exchange_algo_id ON public.orders USING btree (exchange_algo_id) WHERE (exchange_algo_id IS NOT NULL);


--
-- Name: idx_orders_exchange_order_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_orders_exchange_order_id ON public.orders USING btree (exchange_order_id) WHERE (exchange_order_id IS NOT NULL);


--
-- Name: idx_orders_parent_algo; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_orders_parent_algo ON public.orders USING btree (parent_algo_order_id) WHERE (parent_algo_order_id IS NOT NULL);


--
-- Name: idx_orders_target_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_orders_target_id ON public.orders USING btree (target_id) WHERE (target_id IS NOT NULL);


--
-- Name: idx_orders_trade_purpose; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_orders_trade_purpose ON public.orders USING btree (trade_id, purpose);


--
-- Name: idx_orders_user_status; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_orders_user_status ON public.orders USING btree (user_id, status);


--
-- Name: idx_price_alerts_active_instrument; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_price_alerts_active_instrument ON public.price_alerts USING btree (instrument_id, target_price) WHERE (is_active = true);


--
-- Name: idx_price_alerts_user_created; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_price_alerts_user_created ON public.price_alerts USING btree (user_id, created_at DESC);


--
-- Name: idx_signal_targets_signal_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_signal_targets_signal_id ON public.signal_targets USING btree (signal_id);


--
-- Name: idx_signals_exchange_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_signals_exchange_id ON public.signals USING btree (exchange_id);


--
-- Name: idx_signals_instrument_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_signals_instrument_id ON public.signals USING btree (instrument_id);


--
-- Name: idx_signals_user_created_at; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_signals_user_created_at ON public.signals USING btree (user_id, created_at DESC);


--
-- Name: idx_signals_validation_status; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_signals_validation_status ON public.signals USING btree (validation_status);


--
-- Name: idx_trade_events_account_created; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_trade_events_account_created ON public.trade_events USING btree (exchange_account_id, created_at DESC) WHERE (exchange_account_id IS NOT NULL);


--
-- Name: idx_trade_events_payload_gin; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_trade_events_payload_gin ON public.trade_events USING gin (payload jsonb_path_ops);


--
-- Name: idx_trade_events_trade_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_trade_events_trade_id ON public.trade_events USING btree (trade_id) WHERE (trade_id IS NOT NULL);


--
-- Name: idx_trade_events_user_created; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_trade_events_user_created ON public.trade_events USING btree (user_id, created_at DESC);


--
-- Name: idx_trade_targets_trade_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_trade_targets_trade_id ON public.trade_targets USING btree (trade_id);


--
-- Name: idx_trades_active_partial; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_trades_active_partial ON public.trades USING btree (user_id, exchange_account_id) WHERE ((status)::text = ANY ((ARRAY['EXECUTING'::character varying, 'WAITING_ENTRY'::character varying, 'OPEN'::character varying, 'PARTIALLY_CLOSED'::character varying])::text[]));


--
-- Name: idx_trades_created_at; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_trades_created_at ON public.trades USING btree (created_at DESC);


--
-- Name: idx_trades_exchange_account_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_trades_exchange_account_id ON public.trades USING btree (exchange_account_id);


--
-- Name: idx_trades_instrument_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_trades_instrument_id ON public.trades USING btree (instrument_id);


--
-- Name: idx_trades_pending_expiry; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_trades_pending_expiry ON public.trades USING btree (approval_expires_at) WHERE ((status)::text = 'PENDING_APPROVAL'::text);


--
-- Name: idx_trades_user_status; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_trades_user_status ON public.trades USING btree (user_id, status);


--
-- Name: idx_user_telegram_identities_chat_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_user_telegram_identities_chat_id ON public.user_telegram_identities USING btree (telegram_chat_id);


--
-- Name: idx_watchlist_items_instrument_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_watchlist_items_instrument_id ON public.watchlist_items USING btree (instrument_id);


--
-- Name: idx_watchlist_items_watchlist_sort; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_watchlist_items_watchlist_sort ON public.watchlist_items USING btree (watchlist_id, sort_order);


--
-- Name: idx_watchlists_user_sort; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_watchlists_user_sort ON public.watchlists USING btree (user_id, sort_order);


--
-- Name: jobs_queue_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX jobs_queue_index ON public.jobs USING btree (queue);


--
-- Name: sessions_last_activity_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX sessions_last_activity_index ON public.sessions USING btree (last_activity);


--
-- Name: sessions_user_id_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX sessions_user_id_index ON public.sessions USING btree (user_id);


--
-- Name: uq_exchange_accounts_default; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX uq_exchange_accounts_default ON public.exchange_accounts USING btree (user_id) WHERE (is_default = true);


--
-- Name: uq_users_email_not_null; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX uq_users_email_not_null ON public.users USING btree (email) WHERE (email IS NOT NULL);


--
-- Name: instruments trg_instruments_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trg_instruments_updated_at BEFORE UPDATE ON public.instruments FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: orders trg_orders_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trg_orders_updated_at BEFORE UPDATE ON public.orders FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: trade_targets trg_trade_targets_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trg_trade_targets_updated_at BEFORE UPDATE ON public.trade_targets FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: trades trg_trades_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trg_trades_updated_at BEFORE UPDATE ON public.trades FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: candles_1m candles_1m_instrument_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.candles_1m
    ADD CONSTRAINT candles_1m_instrument_id_fkey FOREIGN KEY (instrument_id) REFERENCES public.instruments(id) ON DELETE CASCADE;


--
-- Name: chart_drawings chart_drawings_instrument_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.chart_drawings
    ADD CONSTRAINT chart_drawings_instrument_id_fkey FOREIGN KEY (instrument_id) REFERENCES public.instruments(id) ON DELETE CASCADE;


--
-- Name: chart_drawings chart_drawings_layout_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.chart_drawings
    ADD CONSTRAINT chart_drawings_layout_id_fkey FOREIGN KEY (layout_id) REFERENCES public.chart_layouts(id) ON DELETE CASCADE;


--
-- Name: chart_drawings chart_drawings_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.chart_drawings
    ADD CONSTRAINT chart_drawings_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: chart_layouts chart_layouts_instrument_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.chart_layouts
    ADD CONSTRAINT chart_layouts_instrument_id_fkey FOREIGN KEY (instrument_id) REFERENCES public.instruments(id) ON DELETE RESTRICT;


--
-- Name: chart_layouts chart_layouts_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.chart_layouts
    ADD CONSTRAINT chart_layouts_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: daily_risk_ledgers daily_risk_ledgers_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.daily_risk_ledgers
    ADD CONSTRAINT daily_risk_ledgers_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: exchange_accounts exchange_accounts_exchange_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.exchange_accounts
    ADD CONSTRAINT exchange_accounts_exchange_id_fkey FOREIGN KEY (exchange_id) REFERENCES public.exchanges(id);


--
-- Name: exchange_accounts exchange_accounts_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.exchange_accounts
    ADD CONSTRAINT exchange_accounts_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: exchange_credential_secrets exchange_credential_secrets_exchange_account_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.exchange_credential_secrets
    ADD CONSTRAINT exchange_credential_secrets_exchange_account_id_fkey FOREIGN KEY (exchange_account_id) REFERENCES public.exchange_accounts(id) ON DELETE CASCADE;


--
-- Name: daily_risk_ledgers fk_daily_risk_ledgers_account_user; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.daily_risk_ledgers
    ADD CONSTRAINT fk_daily_risk_ledgers_account_user FOREIGN KEY (exchange_account_id, user_id) REFERENCES public.exchange_accounts(id, user_id) ON DELETE CASCADE;


--
-- Name: layout_indicators fk_layout_indicators_layout_user; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.layout_indicators
    ADD CONSTRAINT fk_layout_indicators_layout_user FOREIGN KEY (layout_id, user_id) REFERENCES public.chart_layouts(id, user_id) ON DELETE CASCADE;


--
-- Name: order_fills fk_order_fills_order_trade; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.order_fills
    ADD CONSTRAINT fk_order_fills_order_trade FOREIGN KEY (order_id, trade_id) REFERENCES public.orders(id, trade_id) ON DELETE CASCADE;


--
-- Name: orders fk_orders_target_trade; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.orders
    ADD CONSTRAINT fk_orders_target_trade FOREIGN KEY (target_id, trade_id) REFERENCES public.trade_targets(id, trade_id) ON DELETE CASCADE;


--
-- Name: orders fk_orders_trade_user; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.orders
    ADD CONSTRAINT fk_orders_trade_user FOREIGN KEY (trade_id, user_id) REFERENCES public.trades(id, user_id) ON DELETE CASCADE;


--
-- Name: trade_events fk_trade_events_account_user; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.trade_events
    ADD CONSTRAINT fk_trade_events_account_user FOREIGN KEY (exchange_account_id, user_id) REFERENCES public.exchange_accounts(id, user_id) ON DELETE SET NULL (exchange_account_id);


--
-- Name: trade_events fk_trade_events_trade_user; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.trade_events
    ADD CONSTRAINT fk_trade_events_trade_user FOREIGN KEY (trade_id, user_id) REFERENCES public.trades(id, user_id) ON DELETE SET NULL (trade_id);


--
-- Name: trades fk_trades_account_user; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.trades
    ADD CONSTRAINT fk_trades_account_user FOREIGN KEY (exchange_account_id, user_id) REFERENCES public.exchange_accounts(id, user_id) ON DELETE RESTRICT;


--
-- Name: trades fk_trades_signal_user; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.trades
    ADD CONSTRAINT fk_trades_signal_user FOREIGN KEY (signal_id, user_id) REFERENCES public.signals(id, user_id) ON DELETE RESTRICT;


--
-- Name: instrument_aliases instrument_aliases_exchange_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.instrument_aliases
    ADD CONSTRAINT instrument_aliases_exchange_id_fkey FOREIGN KEY (exchange_id) REFERENCES public.exchanges(id) ON DELETE RESTRICT;


--
-- Name: instrument_aliases instrument_aliases_instrument_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.instrument_aliases
    ADD CONSTRAINT instrument_aliases_instrument_id_fkey FOREIGN KEY (instrument_id) REFERENCES public.instruments(id) ON DELETE CASCADE;


--
-- Name: instruments instruments_exchange_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.instruments
    ADD CONSTRAINT instruments_exchange_id_fkey FOREIGN KEY (exchange_id) REFERENCES public.exchanges(id) ON DELETE RESTRICT;


--
-- Name: market_data_issues market_data_issues_instrument_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.market_data_issues
    ADD CONSTRAINT market_data_issues_instrument_id_fkey FOREIGN KEY (instrument_id) REFERENCES public.instruments(id) ON DELETE CASCADE;


--
-- Name: market_funding_rates market_funding_rates_instrument_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.market_funding_rates
    ADD CONSTRAINT market_funding_rates_instrument_id_fkey FOREIGN KEY (instrument_id) REFERENCES public.instruments(id) ON DELETE CASCADE;


--
-- Name: market_open_interest market_open_interest_instrument_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.market_open_interest
    ADD CONSTRAINT market_open_interest_instrument_id_fkey FOREIGN KEY (instrument_id) REFERENCES public.instruments(id) ON DELETE CASCADE;


--
-- Name: orders orders_parent_algo_order_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.orders
    ADD CONSTRAINT orders_parent_algo_order_id_fkey FOREIGN KEY (parent_algo_order_id) REFERENCES public.orders(id) ON DELETE SET NULL;


--
-- Name: orders orders_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.orders
    ADD CONSTRAINT orders_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: price_alerts price_alerts_instrument_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.price_alerts
    ADD CONSTRAINT price_alerts_instrument_id_fkey FOREIGN KEY (instrument_id) REFERENCES public.instruments(id) ON DELETE CASCADE;


--
-- Name: price_alerts price_alerts_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.price_alerts
    ADD CONSTRAINT price_alerts_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: signal_targets signal_targets_signal_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.signal_targets
    ADD CONSTRAINT signal_targets_signal_id_fkey FOREIGN KEY (signal_id) REFERENCES public.signals(id) ON DELETE CASCADE;


--
-- Name: signals signals_exchange_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.signals
    ADD CONSTRAINT signals_exchange_id_fkey FOREIGN KEY (exchange_id) REFERENCES public.exchanges(id) ON DELETE RESTRICT;


--
-- Name: signals signals_instrument_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.signals
    ADD CONSTRAINT signals_instrument_id_fkey FOREIGN KEY (instrument_id) REFERENCES public.instruments(id) ON DELETE RESTRICT;


--
-- Name: signals signals_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.signals
    ADD CONSTRAINT signals_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: trade_events trade_events_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.trade_events
    ADD CONSTRAINT trade_events_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: trade_targets trade_targets_trade_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.trade_targets
    ADD CONSTRAINT trade_targets_trade_id_fkey FOREIGN KEY (trade_id) REFERENCES public.trades(id) ON DELETE CASCADE;


--
-- Name: trades trades_instrument_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.trades
    ADD CONSTRAINT trades_instrument_id_fkey FOREIGN KEY (instrument_id) REFERENCES public.instruments(id) ON DELETE RESTRICT;


--
-- Name: trades trades_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.trades
    ADD CONSTRAINT trades_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: user_telegram_identities user_telegram_identities_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_telegram_identities
    ADD CONSTRAINT user_telegram_identities_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: user_trading_profiles user_trading_profiles_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_trading_profiles
    ADD CONSTRAINT user_trading_profiles_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: watchlist_items watchlist_items_instrument_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.watchlist_items
    ADD CONSTRAINT watchlist_items_instrument_id_fkey FOREIGN KEY (instrument_id) REFERENCES public.instruments(id) ON DELETE CASCADE;


--
-- Name: watchlist_items watchlist_items_watchlist_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.watchlist_items
    ADD CONSTRAINT watchlist_items_watchlist_id_fkey FOREIGN KEY (watchlist_id) REFERENCES public.watchlists(id) ON DELETE CASCADE;


--
-- Name: watchlists watchlists_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.watchlists
    ADD CONSTRAINT watchlists_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- PostgreSQL database dump complete
--


