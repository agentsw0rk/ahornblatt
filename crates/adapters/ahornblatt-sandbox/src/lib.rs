//! ToolRuntime adapter: runs tool code as a WASM module in wasmtime (ADR-0014, ADR-0029).
//!
//! Tool ABI v1: core module without imports, with the exports `memory`, `gw_alloc` and
//! `gw_call`; input and output as UTF-8 JSON. Tool ABI v2 (ADR-0135) adds exactly one import,
//! `ahornblatt::http_request`, and only runs with a network grant. Every call runs in a fresh instance with a fuel
//! and memory limit, and optionally a time limit; a tool package can ask for stricter limits
//! per tool (ADR-0124).

use std::collections::BTreeMap;
use std::sync::{Arc, Once};
use std::time::{Duration, Instant};

use ahornblatt_tools::{
    DynTool, GuestHttpRequest, Masker, NetworkGrant, ToolArtifact, ToolDescriptor, ToolError,
    ToolHttp, ToolLimits, ToolRuntime, error_json,
};
use futures_util::future::BoxFuture;
use serde_json::Value;
use wasmtime::{
    Caller, Config, Engine, Extern, ExternType, Instance, InstancePre, Linker, Module, Store,
    StoreLimits, StoreLimitsBuilder, ValType,
};

/// A v2 tool without a time limit of its own may run this long per call (ADR-0135).
pub const DEFAULT_V2_TIME: Duration = Duration::from_secs(120);
/// The request JSON a module hands to the host may be this large.
pub const MAX_REQUEST_JSON: usize = 2 * 1024 * 1024;
/// At most this many requests per tool call.
pub const MAX_REQUESTS_PER_CALL: u32 = 32;

/// The network of a runtime: the port and the grants by tool name.
#[derive(Clone)]
struct Network {
    http: Arc<dyn ToolHttp>,
    grants: BTreeMap<String, Arc<NetworkGrant>>,
}

/// What the host functions of a v2 call know.
struct NetState {
    grant: Arc<NetworkGrant>,
    http: Arc<dyn ToolHttp>,
    masker: Masker,
    deadline: Instant,
    requests: u32,
}

struct HostState {
    limits: StoreLimits,
    net: Option<NetState>,
}

/// Limits for every tool call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Compute budget (wasmtime fuel) per call.
    pub fuel: u64,
    /// Maximum size of the linear memory in bytes.
    pub max_memory_bytes: usize,
    /// Wall-clock time per call; `None`: no time limit.
    pub time: Option<Duration>,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            fuel: 100_000_000,
            max_memory_bytes: 64 * 1024 * 1024,
            time: None,
        }
    }
}

impl Limits {
    /// The stricter of these limits and the ones a package asks for (ADR-0124).
    pub fn stricter(&self, package: &ToolLimits) -> Self {
        let memory = package
            .memory_mib
            .map(|mib| usize::try_from(mib.saturating_mul(1024 * 1024)).unwrap_or(usize::MAX));
        let time = package.time_ms.map(Duration::from_millis);
        Self {
            fuel: package.fuel.map_or(self.fuel, |fuel| fuel.min(self.fuel)),
            max_memory_bytes: memory.map_or(self.max_memory_bytes, |memory| {
                memory.min(self.max_memory_bytes)
            }),
            time: match (self.time, time) {
                (Some(host), Some(package)) => Some(host.min(package)),
                (host, package) => host.or(package),
            },
        }
    }
}

/// How often the epoch of an engine advances: the granularity of time limits.
const TICK: Duration = Duration::from_millis(5);

/// Loads tool artifacts into a wasmtime sandbox.
#[derive(Clone)]
pub struct SandboxRuntime {
    engine: Engine,
    limits: Limits,
    /// Starts the epoch ticker once, when the first tool with a time limit is loaded.
    ticker: Arc<Once>,
    network: Option<Network>,
    fallback_grant: Option<Arc<NetworkGrant>>,
}

impl SandboxRuntime {
    /// Sandbox with default limits.
    pub fn new() -> Result<Self, ToolError> {
        Self::with_limits(Limits::default())
    }

    /// Sandbox with custom limits.
    pub fn with_limits(limits: Limits) -> Result<Self, ToolError> {
        let mut config = Config::new();
        config.consume_fuel(true);
        config.epoch_interruption(true);
        let engine = Engine::new(&config).map_err(execution)?;
        Ok(Self {
            engine,
            limits,
            ticker: Arc::new(Once::new()),
            network: None,
            fallback_grant: None,
        })
    }

    /// Sandbox whose v2 modules may use the network: `http` performs the requests, `grants`
    /// maps tool names to their grants (ADR-0135). Without a grant a v2 module is refused.
    pub fn with_network(
        limits: Limits,
        http: Arc<dyn ToolHttp>,
        grants: BTreeMap<String, Arc<NetworkGrant>>,
    ) -> Result<Self, ToolError> {
        let mut runtime = Self::with_limits(limits)?;
        runtime.network = Some(Network { http, grants });
        Ok(runtime)
    }

    /// The grant of v2 tools that have none of their own (self-made and `tools_dir` tools).
    /// Needs a runtime made with [`SandboxRuntime::with_network`].
    pub fn with_fallback_grant(mut self, grant: Option<Arc<NetworkGrant>>) -> Self {
        self.fallback_grant = grant;
        self
    }

    fn tool(
        &self,
        artifact: &ToolArtifact,
        descriptor: ToolDescriptor,
        limits: Limits,
    ) -> Result<Arc<dyn DynTool>, ToolError> {
        let module = Module::new(&self.engine, &artifact.bytes).map_err(execution)?;
        let mut limits = limits;
        let v2 = if module.imports().len() == 0 {
            None
        } else {
            Some(self.v2_parts(&artifact.name, &module)?)
        };
        if v2.is_some() && limits.time.is_none() {
            limits.time = Some(DEFAULT_V2_TIME);
        }
        if limits.time.is_some() {
            self.start_ticker();
        }
        Ok(Arc::new(SandboxTool {
            engine: self.engine.clone(),
            module,
            descriptor,
            limits,
            v2,
        }))
    }

    /// Checks the imports of a module (only `ahornblatt::http_request`, type `(i32, i32) -> i64`),
    /// finds its grant and prepares the linker (ADR-0135).
    fn v2_parts(&self, name: &str, module: &Module) -> Result<V2, ToolError> {
        let mut other = Vec::new();
        for import in module.imports() {
            let target = format!("{}::{}", import.module(), import.name());
            if target != "ahornblatt::http_request" {
                other.push(target);
                continue;
            }
            let right_type = match import.ty() {
                ExternType::Func(func) => {
                    let params: Vec<ValType> = func.params().collect();
                    let results: Vec<ValType> = func.results().collect();
                    matches!(params.as_slice(), [ValType::I32, ValType::I32])
                        && matches!(results.as_slice(), [ValType::I64])
                }
                _ => false,
            };
            if !right_type {
                return Err(ToolError::Execution(format!(
                    "tool '{name}': ahornblatt::http_request has the wrong type (expected (i32, i32) -> i64)"
                )));
            }
        }
        if !other.is_empty() {
            return Err(ToolError::Execution(format!(
                "tool '{name}' imports {} – a tool may import only ahornblatt::http_request (tool ABI v2, ADR-0135)",
                other.join(", ")
            )));
        }
        let granted = self.network.as_ref().and_then(|network| {
            network
                .grants
                .get(name)
                .or(self.fallback_grant.as_ref())
                .map(|grant| (network.http.clone(), grant.clone()))
        });
        let Some((http, grant)) = granted else {
            return Err(ToolError::Execution(format!(
                "tool '{name}' calls ahornblatt::http_request but the spec grants it no network access: add \"network\": {{ \"allowed_hosts\": [...] }} to its entry in tools (self-made and tools_dir tools: grant it with self_tools.network)"
            )));
        };
        let mut linker: Linker<HostState> = Linker::new(&self.engine);
        linker
            .func_wrap_async(
                "ahornblatt",
                "http_request",
                |mut caller: Caller<'_, HostState>, (ptr, len): (i32, i32)| {
                    Box::new(async move { http_request(&mut caller, ptr, len).await })
                },
            )
            .map_err(execution)?;
        let pre = linker.instantiate_pre(module).map_err(execution)?;
        Ok(V2 { pre, http, grant })
    }

    /// Advances the epoch of the engine every [`TICK`] for as long as the engine lives, once
    /// per engine: time limits are counted in epochs.
    fn start_ticker(&self) {
        let engine = self.engine.weak();
        self.ticker.call_once(|| {
            std::thread::spawn(move || {
                while let Some(engine) = engine.upgrade() {
                    engine.increment_epoch();
                    drop(engine);
                    std::thread::sleep(TICK);
                }
            });
        });
    }
}

impl ToolRuntime for SandboxRuntime {
    fn instantiate(
        &self,
        artifact: &ToolArtifact,
        descriptor: ToolDescriptor,
    ) -> Result<Arc<dyn DynTool>, ToolError> {
        self.tool(artifact, descriptor, self.limits)
    }

    fn instantiate_limited(
        &self,
        artifact: &ToolArtifact,
        descriptor: ToolDescriptor,
        limits: &ToolLimits,
    ) -> Result<Arc<dyn DynTool>, ToolError> {
        self.tool(artifact, descriptor, self.limits.stricter(limits))
    }
}

/// What a v2 tool needs besides the module.
struct V2 {
    pre: InstancePre<HostState>,
    http: Arc<dyn ToolHttp>,
    grant: Arc<NetworkGrant>,
}

/// A tool whose code runs in the sandbox.
struct SandboxTool {
    engine: Engine,
    module: Module,
    descriptor: ToolDescriptor,
    limits: Limits,
    v2: Option<V2>,
}

impl SandboxTool {
    /// A fresh store with the limits of this tool.
    fn store(&self, net: Option<NetState>) -> Result<Store<HostState>, ToolError> {
        let limits = StoreLimitsBuilder::new()
            .memory_size(self.limits.max_memory_bytes)
            .build();
        let mut store = Store::new(&self.engine, HostState { limits, net });
        store.limiter(|state| &mut state.limits);
        store.set_fuel(self.limits.fuel).map_err(execution)?;
        match self.limits.time {
            Some(time) => {
                let ticks = time.as_nanos().div_ceil(TICK.as_nanos()).max(1) as u64;
                // One more: the first tick may come right away.
                store.set_epoch_deadline(ticks + 1);
            }
            None => store.set_epoch_deadline(u64::MAX / 2),
        }
        Ok(store)
    }

    fn instantiation_error(&self, error: wasmtime::Error) -> ToolError {
        let text = error.to_string();
        if text.contains("memory") || text.contains("resource limit") {
            ToolError::Execution(format!(
                "the tool needs more memory than its limit ({} bytes): {text}",
                self.limits.max_memory_bytes
            ))
        } else {
            execution(error)
        }
    }

    /// Executes a v1 call in a fresh instance (synchronously).
    fn run(&self, args: &Value) -> Result<String, ToolError> {
        let mut store = self.store(None)?;
        let instance = Instance::new(&mut store, &self.module, &[])
            .map_err(|error| self.instantiation_error(error))?;
        let memory = instance
            .get_memory(&mut store, "memory")
            .ok_or_else(|| ToolError::Execution("module exports no memory".into()))?;
        let alloc = instance
            .get_typed_func::<i32, i32>(&mut store, "gw_alloc")
            .map_err(execution)?;
        let call = instance
            .get_typed_func::<(i32, i32), i64>(&mut store, "gw_call")
            .map_err(execution)?;

        let input = serde_json::to_vec(args).map_err(execution)?;
        let input_len = i32::try_from(input.len()).map_err(execution)?;
        let input_ptr = alloc.call(&mut store, input_len).map_err(execution)?;
        memory
            .write(&mut store, offset(input_ptr)?, &input)
            .map_err(execution)?;

        let packed = call
            .call(&mut store, (input_ptr, input_len))
            .map_err(|error| call_error(error, self.limits.time))? as u64;
        let (output_ptr, output_len) = ((packed >> 32) as usize, (packed & 0xffff_ffff) as usize);
        let mut output = vec![0; output_len];
        memory
            .read(&store, output_ptr, &mut output)
            .map_err(execution)?;

        parse_output(&output, &Masker::default())
    }

    /// Executes a v2 call: the guest runs on a fiber, so a request it makes suspends the call
    /// while the executor thread stays free.
    async fn run_v2(&self, v2: &V2, args: &Value) -> Result<String, ToolError> {
        let masker = v2.grant.masker();
        let mut store = self.store(Some(NetState {
            grant: v2.grant.clone(),
            http: v2.http.clone(),
            masker: masker.clone(),
            deadline: Instant::now() + self.limits.time.unwrap_or(DEFAULT_V2_TIME),
            requests: 0,
        }))?;
        let instance = v2
            .pre
            .instantiate_async(&mut store)
            .await
            .map_err(|error| self.instantiation_error(error))?;
        let memory = instance
            .get_memory(&mut store, "memory")
            .ok_or_else(|| ToolError::Execution("module exports no memory".into()))?;
        let alloc = instance
            .get_typed_func::<i32, i32>(&mut store, "gw_alloc")
            .map_err(execution)?;
        let call = instance
            .get_typed_func::<(i32, i32), i64>(&mut store, "gw_call")
            .map_err(execution)?;
        let input = serde_json::to_vec(args).map_err(execution)?;
        let input_len = i32::try_from(input.len()).map_err(execution)?;
        let input_ptr = alloc
            .call_async(&mut store, input_len)
            .await
            .map_err(execution)?;
        memory
            .write(&mut store, offset(input_ptr)?, &input)
            .map_err(execution)?;
        let packed = call
            .call_async(&mut store, (input_ptr, input_len))
            .await
            .map_err(|error| call_error(error, self.limits.time))? as u64;
        let (output_ptr, output_len) = ((packed >> 32) as usize, (packed & 0xffff_ffff) as usize);
        let mut output = vec![0; output_len];
        memory
            .read(&store, output_ptr, &mut output)
            .map_err(execution)?;
        parse_output(&output, &masker)
    }
}

/// The `{"ok":…}`/`{"err":…}` answer of `gw_call`; texts are masked.
fn parse_output(output: &[u8], masker: &Masker) -> Result<String, ToolError> {
    let output: Value = serde_json::from_slice(output).map_err(execution)?;
    match (output.get("ok"), output.get("err")) {
        (Some(Value::String(text)), _) => Ok(masker.mask(text)),
        (_, Some(Value::String(error))) => Err(ToolError::Execution(masker.mask(error))),
        _ => Err(ToolError::Execution(format!(
            "invalid tool answer: {output}"
        ))),
    }
}

/// The host function `ahornblatt::http_request`.
async fn http_request(
    caller: &mut Caller<'_, HostState>,
    ptr: i32,
    len: i32,
) -> wasmtime::Result<i64> {
    let (grant, http, masker, count, deadline) = {
        let net = caller
            .data_mut()
            .net
            .as_mut()
            .ok_or_else(|| wasmtime::Error::msg("http_request: no network state"))?;
        net.requests += 1;
        (
            net.grant.clone(),
            net.http.clone(),
            net.masker.clone(),
            net.requests,
            net.deadline,
        )
    };
    let memory = caller
        .get_export("memory")
        .and_then(Extern::into_memory)
        .ok_or_else(|| wasmtime::Error::msg("http_request: the module exports no memory"))?;
    let (start, length) = (
        usize::try_from(ptr).map_err(|_| out_of_bounds())?,
        usize::try_from(len).map_err(|_| out_of_bounds())?,
    );
    let answer = if count > MAX_REQUESTS_PER_CALL {
        error_json(
            &format!("refused: at most {MAX_REQUESTS_PER_CALL} requests per tool call"),
            &masker,
        )
    } else if length > MAX_REQUEST_JSON {
        error_json("refused: the request is larger than 2 MiB", &masker)
    } else {
        let bytes = memory
            .data(&*caller)
            .get(start..start.checked_add(length).ok_or_else(out_of_bounds)?)
            .ok_or_else(out_of_bounds)?
            .to_vec();
        match std::str::from_utf8(&bytes) {
            Err(_) => error_json("the request is not valid UTF-8", &masker),
            Ok(text) => match GuestHttpRequest::from_json(text) {
                Err(reason) => error_json(&reason, &masker),
                Ok(request) => {
                    // What is left of the tool's time bounds the request (the epoch deadline is
                    // only looked at when the guest runs again).
                    let left = deadline.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        error_json("the tool's time limit is used up", &masker)
                    } else {
                        let timeout = grant.request_timeout.min(left);
                        match http.send(&grant, request, timeout).await {
                            Ok(response) => response.to_json(&masker),
                            Err(reason) => error_json(&reason, &masker),
                        }
                    }
                }
            },
        }
    };
    write_answer(caller, &answer).await
}

fn out_of_bounds() -> wasmtime::Error {
    wasmtime::Error::msg("http_request: the request is out of bounds of the module's memory")
}

/// Copies `answer` into guest memory obtained from the guest's own `gw_alloc` and packs
/// pointer and length like `gw_call` does.
async fn write_answer(caller: &mut Caller<'_, HostState>, answer: &str) -> wasmtime::Result<i64> {
    let memory = caller
        .get_export("memory")
        .and_then(Extern::into_memory)
        .ok_or_else(|| wasmtime::Error::msg("http_request: the module exports no memory"))?;
    let alloc = caller
        .get_export("gw_alloc")
        .and_then(Extern::into_func)
        .ok_or_else(|| wasmtime::Error::msg("http_request: the module exports no gw_alloc"))?
        .typed::<i32, i32>(&*caller)?;
    let bytes = answer.as_bytes();
    let length = i32::try_from(bytes.len())
        .map_err(|_| wasmtime::Error::msg("http_request: the answer is too large"))?;
    let pointer = alloc.call_async(&mut *caller, length).await?;
    let start = usize::try_from(pointer)
        .map_err(|_| wasmtime::Error::msg("http_request: gw_alloc returned a bad pointer"))?;
    memory.write(&mut *caller, start, bytes)?;
    Ok(((pointer as u32 as i64) << 32) | i64::from(length as u32))
}

impl DynTool for SandboxTool {
    fn name(&self) -> &str {
        &self.descriptor.name
    }

    fn descriptor(&self) -> ToolDescriptor {
        self.descriptor.clone()
    }

    fn call_json(&self, args: Value) -> BoxFuture<'_, Result<String, ToolError>> {
        match &self.v2 {
            None => {
                let result = self.run(&args);
                Box::pin(async move { result })
            }
            Some(v2) => Box::pin(async move { self.run_v2(v2, &args).await }),
        }
    }
}

fn offset(pointer: i32) -> Result<usize, ToolError> {
    usize::try_from(pointer).map_err(execution)
}

fn execution(error: impl std::fmt::Display) -> ToolError {
    ToolError::Execution(error.to_string())
}

/// Translates errors while executing the tool code; an exhausted fuel limit is reported in a
/// way the LLM understands.
fn call_error(error: wasmtime::Error, time: Option<Duration>) -> ToolError {
    match error.downcast_ref::<wasmtime::Trap>() {
        Some(wasmtime::Trap::OutOfFuel) => ToolError::Execution(
            "the tool's compute budget is exhausted (fuel limit) – probably an endless loop".into(),
        ),
        Some(wasmtime::Trap::Interrupt) => ToolError::Execution(format!(
            "the tool ran longer than its time limit ({} ms) and was stopped",
            time.map_or(0, |time| time.as_millis())
        )),
        _ => ToolError::Execution(format!("{error:#}")),
    }
}
