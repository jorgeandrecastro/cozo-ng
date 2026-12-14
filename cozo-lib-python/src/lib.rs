/*
 * Copyright 2022, The Cozo Project Authors.
 *
 * This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
 * If a copy of the MPL was not distributed with this file,
 * You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Python bindings for the Cozo-NG embedded database.
//!
//! The crates.io package is `cozo-ng-python`; the native extension module is
//! `cozo_embedded`. The Python API and installation instructions are in the
//! crate README.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use miette::{IntoDiagnostic, Report, Result};
use pyo3::create_exception;
use pyo3::exceptions::{PyException, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{
    PyBool, PyByteArray, PyBytes, PyDict, PyFrozenSet, PyList, PyLong, PySet, PyString, PyTuple,
};
use serde_json::json;

use cozo::*;

const DB_CLOSED_MSG: &str = "database closed";

create_exception!(
    cozo_embedded,
    CozoError,
    PyException,
    "A Cozo script or operation failed. `args[0]` holds the decoded JSON \
     diagnostics; the same payload is also available as `.diagnostics`, with \
     `.display` and `.query` convenience attributes."
);

create_exception!(
    cozo_embedded,
    DatabaseClosedError,
    CozoError,
    "Raised when an operation is attempted on a closed database."
);

// ---------------------------------------------------------------------------
// Error helpers
// ---------------------------------------------------------------------------

/// Converts a miette report into a `CozoError` (text message in `args[0]`).
fn report2py(r: Report) -> PyErr {
    CozoError::new_err(r.to_string())
}

/// Converts a Cozo error into a `CozoError` whose first argument is the
/// decoded JSON diagnostics (as produced by `format_error_as_json`). The
/// diagnostics dict is also attached as `.diagnostics`, along with `.display`
/// and `.query` convenience attributes.
fn report_to_pyerr(py: Python<'_>, err: Report, query: &str) -> PyErr {
    let reports = format_error_as_json(err, Some(query)).to_string();
    match py
        .import("json")
        .and_then(|m| m.getattr("loads"))
        .and_then(|f| f.call1((reports.as_str(),)))
    {
        Ok(msg) => {
            let diagnostics = PyObject::from(msg);
            let err = CozoError::new_err(diagnostics.clone_ref(py));
            let value = err.value(py);
            let _ = value.setattr("diagnostics", diagnostics.as_ref(py));
            if let Ok(d) = diagnostics.as_ref(py).downcast::<PyDict>() {
                if let Ok(Some(display)) = d.get_item("display") {
                    let _ = value.setattr("display", display);
                }
            }
            let _ = value.setattr("query", query);
            err
        }
        Err(e) => e,
    }
}

fn closed_err() -> PyErr {
    DatabaseClosedError::new_err(DB_CLOSED_MSG)
}

fn ensure_callable(obj: &PyAny, what: &str) -> PyResult<()> {
    if obj.is_callable() {
        Ok(())
    } else {
        Err(PyTypeError::new_err(format!("{what} must be callable")))
    }
}

/// Accepts a `str` or any `os.PathLike` database path.
fn path_arg_to_string(ob: &PyAny) -> PyResult<String> {
    if let Ok(s) = ob.extract::<String>() {
        return Ok(s);
    }
    let py = ob.py();
    let converted = py.import("os")?.getattr("fspath")?.call1((ob,))?;
    converted
        .extract::<String>()
        .map_err(|_| PyTypeError::new_err("path must be a str or os.PathLike"))
}

/// Accepts the engine options as a JSON string, a dict, or `None` (empty).
fn options_arg_to_string(ob: Option<&PyAny>) -> PyResult<String> {
    let Some(ob) = ob else {
        return Ok("{}".to_string());
    };
    if ob.is_none() {
        return Ok("{}".to_string());
    }
    if let Ok(s) = ob.extract::<String>() {
        return Ok(if s.is_empty() { "{}".to_string() } else { s });
    }
    if ob.downcast::<PyDict>().is_ok() {
        return match py_to_value(ob)? {
            DataValue::Json(JsonData(j)) => Ok(j.to_string()),
            _ => Err(PyTypeError::new_err("options must be a str, dict or None")),
        };
    }
    Err(PyTypeError::new_err("options must be a str, dict or None"))
}

fn type_name(ob: &PyAny) -> String {
    ob.get_type()
        .name()
        .map(|n| n.to_string())
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Python -> Cozo conversions
// ---------------------------------------------------------------------------

fn py_to_rows(ob: &PyAny) -> PyResult<Vec<Vec<DataValue>>> {
    let rows = ob.extract::<Vec<Vec<&PyAny>>>()?;
    rows.into_iter()
        .map(|row| row.into_iter().map(py_to_value).collect::<PyResult<_>>())
        .collect()
}

fn py_to_named_rows(ob: &PyAny) -> PyResult<NamedRows> {
    let d = ob.downcast::<PyDict>()?;
    let rows = d
        .get_item("rows")?
        .ok_or_else(|| PyException::new_err("named rows must contain 'rows'"))?;
    let rows = py_to_rows(rows)?;
    let headers = d
        .get_item("headers")?
        .ok_or_else(|| PyException::new_err("named rows must contain 'headers'"))?;
    let headers = headers.extract::<Vec<String>>()?;
    Ok(NamedRows::new(headers, rows))
}

/// Converts a `uuid.UUID` into a Cozo UUID value, if `ob` is one.
fn value_from_uuid(ob: &PyAny) -> Option<PyResult<DataValue>> {
    let py = ob.py();
    let uuid_cls = py.import("uuid").ok()?.getattr("UUID").ok()?;
    if !ob.is_instance(uuid_cls).unwrap_or(false) {
        return None;
    }
    let parsed = ob
        .call_method0("__str__")
        .and_then(|s| s.extract::<String>())
        .and_then(|s| {
            uuid::Uuid::parse_str(&s)
                .map(|u| DataValue::Uuid(UuidWrapper(u)))
                .map_err(|e| PyValueError::new_err(format!("invalid UUID: {e}")))
        });
    Some(parsed)
}

/// Converts array-like objects (NumPy arrays, `array.array`, `memoryview`)
/// into Cozo values, using Python-level duck typing (the `PyBuffer` API is
/// unavailable under the limited ABI):
/// 1-D float arrays become `DataValue::Vec`, `memoryview`s become `Bytes`,
/// other array-likes (int dtype, multi-dimensional) go through `tolist()`
/// and become (possibly nested) `List`s.
fn value_from_array_like(ob: &PyAny) -> Option<PyResult<DataValue>> {
    let tolist = || -> PyResult<Vec<f64>> {
        let lst = ob.call_method0("tolist")?;
        lst.extract::<Vec<f64>>()
    };
    if type_name(ob) == "memoryview" {
        let format = ob
            .getattr("format")
            .and_then(|f| f.extract::<String>())
            .unwrap_or_default();
        if format == "d" || format == "f" {
            return Some(tolist().map(|v| DataValue::Vec(Vector::F64(ndarray::Array1::from_vec(v)))));
        }
        let bytes = (|| -> PyResult<Vec<u8>> {
            let b = ob.call_method0("tobytes")?;
            b.extract::<Vec<u8>>()
        })();
        return Some(bytes.map(DataValue::Bytes));
    }
    // NumPy arrays: dtype.kind == "f" and ndim == 1 -> Vec, everything else
    // via tolist() as (nested) lists.
    if let Ok(dtype) = ob.getattr("dtype") {
        let kind = dtype
            .getattr("kind")
            .and_then(|k| k.extract::<String>())
            .unwrap_or_default();
        let ndim = ob
            .getattr("ndim")
            .and_then(|n| n.extract::<usize>())
            .unwrap_or(0);
        if kind == "f" && ndim == 1 {
            return Some(tolist().map(|v| DataValue::Vec(Vector::F64(ndarray::Array1::from_vec(v)))));
        }
        if ob.getattr("tolist").map(|m| m.is_callable()).unwrap_or(false) {
            return Some((|| -> PyResult<DataValue> {
                let lst = ob.call_method0("tolist")?;
                py_to_value(lst)
            })());
        }
        return None;
    }
    // array.array: typecode "d"/"f" -> Vec, other typecodes -> List.
    if let Ok(typecode) = ob.getattr("typecode").and_then(|t| t.extract::<String>()) {
        if typecode == "d" || typecode == "f" {
            return Some(tolist().map(|v| DataValue::Vec(Vector::F64(ndarray::Array1::from_vec(v)))));
        }
        if ob.getattr("tolist").map(|m| m.is_callable()).unwrap_or(false) {
            return Some((|| -> PyResult<DataValue> {
                let lst = ob.call_method0("tolist")?;
                py_to_value(lst)
            })());
        }
    }
    None
}

fn py_to_value(ob: &PyAny) -> PyResult<DataValue> {
    if let Some(res) = value_from_uuid(ob) {
        return res;
    }
    Ok(if ob.is_none() {
        DataValue::Null
    } else if let Ok(b) = ob.downcast::<PyBool>() {
        DataValue::from(b.is_true())
    } else if let Ok(i) = ob.extract::<i64>() {
        DataValue::from(i)
    } else if ob.is_instance_of::<PyLong>() {
        // An int that does not fit in i64: refuse instead of silently
        // degrading to a float.
        return Err(PyValueError::new_err(format!(
            "integer {ob} is out of the supported i64 range"
        )));
    } else if let Ok(f) = ob.extract::<f64>() {
        DataValue::from(f)
    } else if let Ok(s) = ob.extract::<String>() {
        DataValue::from(s)
    } else if let Ok(b) = ob.downcast::<PyBytes>() {
        DataValue::Bytes(b.as_bytes().to_vec())
    } else if let Ok(b) = ob.downcast::<PyByteArray>() {
        // Safe copy: no reference into a buffer that Python may mutate.
        DataValue::Bytes(b.to_vec())
    } else if let Ok(l) = ob.downcast::<PyTuple>() {
        let mut coll = Vec::with_capacity(l.len());
        for el in l {
            coll.push(py_to_value(el)?);
        }
        DataValue::List(coll)
    } else if let Ok(l) = ob.downcast::<PyList>() {
        let mut coll = Vec::with_capacity(l.len());
        for el in l {
            coll.push(py_to_value(el)?);
        }
        DataValue::List(coll)
    } else if let Ok(s) = ob.downcast::<PySet>() {
        let mut coll = BTreeSet::new();
        for el in s {
            coll.insert(py_to_value(el)?);
        }
        DataValue::Set(coll)
    } else if let Ok(s) = ob.downcast::<PyFrozenSet>() {
        let mut coll = BTreeSet::new();
        for el in s {
            coll.insert(py_to_value(el)?);
        }
        DataValue::Set(coll)
    } else if let Ok(d) = ob.downcast::<PyDict>() {
        let mut coll = serde_json::Map::default();
        for (k, v) in d {
            let k: String = k.extract().map_err(|_| {
                PyTypeError::new_err("JSON object keys must be strings")
            })?;
            let v = serde_json::Value::from(py_to_value(v)?);
            coll.insert(k, v);
        }
        DataValue::Json(JsonData(json!(coll)))
    } else if let Some(res) = value_from_array_like(ob) {
        return res;
    } else {
        return Err(PyTypeError::new_err(format!(
            "Cannot convert {ob} into Cozo value"
        )));
    })
}

fn convert_params(ob: &PyDict) -> PyResult<BTreeMap<String, DataValue>> {
    let mut ret = BTreeMap::new();
    for (k, v) in ob {
        let k: String = k.extract()?;
        let v = py_to_value(v)?;
        ret.insert(k, v);
    }
    Ok(ret)
}

fn convert_params_opt(ob: Option<&PyDict>) -> PyResult<BTreeMap<String, DataValue>> {
    match ob {
        Some(d) => convert_params(d),
        None => Ok(BTreeMap::new()),
    }
}

type CallbackHandles = Arc<Mutex<BTreeMap<u32, (std::thread::ThreadId, std::thread::JoinHandle<()>)>>>;

/// Removes a callback thread handle and joins it (unless called from the
/// callback thread itself, which would deadlock).
fn join_callback(handles: &CallbackHandles, id: u32) {
    let handle = {
        let mut map = handles.lock().unwrap_or_else(|e| e.into_inner());
        map.remove(&id)
    };
    if let Some((tid, handle)) = handle {
        if tid != std::thread::current().id() {
            let _ = handle.join();
        }
    }
}

fn join_all_callbacks(handles: &CallbackHandles) {
    let drained: Vec<_> = {
        let mut map = handles.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *map).into_iter().collect()
    };
    let current = std::thread::current().id();
    for (_, (tid, handle)) in drained {
        if tid != current {
            let _ = handle.join();
        }
    }
}

// ---------------------------------------------------------------------------
// Cozo -> Python conversions
// ---------------------------------------------------------------------------

fn options_to_py(opts: BTreeMap<String, DataValue>, py: Python<'_>) -> PyResult<PyObject> {
    let ret = PyDict::new(py);
    for (k, v) in opts {
        ret.set_item(k, value_to_py(v, py))?;
    }
    Ok(ret.into())
}

fn json_to_py(val: serde_json::Value, py: Python<'_>) -> PyObject {
    match val {
        serde_json::Value::Null => py.None(),
        serde_json::Value::Bool(b) => b.into_py(py),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                i.into_py(py)
            } else if let Some(f) = n.as_f64() {
                f.into_py(py)
            } else {
                py.None()
            }
        }
        serde_json::Value::String(s) => s.into_py(py),
        serde_json::Value::Array(a) => {
            let vs: Vec<_> = a.into_iter().map(|v| json_to_py(v, py)).collect();
            vs.into_py(py)
        }
        serde_json::Value::Object(o) => {
            let d = PyDict::new(py);
            for (k, v) in o {
                d.set_item(k, json_to_py(v, py))
                    .expect("setting an item on a fresh dict cannot fail");
            }
            d.into()
        }
    }
}

fn value_to_py(val: DataValue, py: Python<'_>) -> PyObject {
    match val {
        DataValue::Null => py.None(),
        DataValue::Bool(b) => b.into_py(py),
        DataValue::Num(num) => match num {
            Num::Int(i) => i.into_py(py),
            Num::Float(f) => f.into_py(py),
        },
        DataValue::Str(s) => s.as_str().into_py(py),
        DataValue::Bytes(b) => PyBytes::new(py, &b).into(),
        DataValue::Uuid(uuid) => uuid.0.to_string().into_py(py),
        DataValue::Regex(rx) => rx.0.as_str().into_py(py),
        DataValue::List(l) => {
            let vs: Vec<_> = l.into_iter().map(|v| value_to_py(v, py)).collect();
            vs.into_py(py)
        }
        DataValue::Set(l) => {
            let vs: Vec<_> = l.into_iter().map(|v| value_to_py(v, py)).collect();
            vs.into_py(py)
        }
        DataValue::Validity(vld) => {
            [vld.timestamp.0 .0.into_py(py), vld.is_assert.0.into_py(py)].into_py(py)
        }
        DataValue::Bot => py.None(),
        DataValue::Vec(v) => match v {
            Vector::F32(a) => {
                let vs: Vec<_> = a.into_iter().map(|v| v.into_py(py)).collect();
                vs.into_py(py)
            }
            Vector::F64(a) => {
                let vs: Vec<_> = a.into_iter().map(|v| v.into_py(py)).collect();
                vs.into_py(py)
            }
        },
        DataValue::Json(JsonData(j)) => json_to_py(j, py),
    }
}

fn rows_to_py_rows(rows: Vec<Vec<DataValue>>, py: Python<'_>) -> PyObject {
    rows.into_iter()
        .map(|row| {
            row.into_iter()
                .map(|val| value_to_py(val, py))
                .collect::<Vec<_>>()
                .into_py(py)
        })
        .collect::<Vec<_>>()
        .into_py(py)
}

/// Converts a fixed-rule callback return value into `NamedRows`. Accepts a
/// `NamedRows` dict (`{"headers": [...], "rows": [...]}`), a
/// `(headers, rows)` tuple, or a bare list of rows (legacy form, using the
/// first input relation's headers).
fn fixed_rule_result_to_named_rows(
    ob: &PyAny,
    fallback_headers: Vec<String>,
) -> PyResult<NamedRows> {
    if ob.downcast::<PyDict>().is_ok() {
        return py_to_named_rows(ob);
    }
    if let Ok(t) = ob.downcast::<PyTuple>() {
        if t.len() == 2 {
            if let Ok(headers) = t.get_item(0)?.extract::<Vec<String>>() {
                let rows = py_to_rows(t.get_item(1)?)?;
                return Ok(NamedRows::new(headers, rows));
            }
        }
    }
    let rows = py_to_rows(ob)?;
    // Legacy bare-rows return: reuse the input headers only when the arity
    // matches, otherwise keep the historical empty headers.
    let headers = if !fallback_headers.is_empty()
        && rows.iter().all(|r| r.len() == fallback_headers.len())
    {
        fallback_headers
    } else {
        Vec::new()
    };
    Ok(NamedRows::new(headers, rows))
}

fn named_rows_to_py(named_rows: NamedRows, py: Python<'_>) -> PyObject {
    let rows = rows_to_py_rows(named_rows.rows, py);
    let headers = named_rows.headers.into_py(py);
    let next = match named_rows.next {
        None => py.None(),
        Some(nxt) => named_rows_to_py(*nxt, py),
    };
    BTreeMap::from([("rows", rows), ("headers", headers), ("next", next)]).into_py(py)
}

// ---------------------------------------------------------------------------
// Classes
// ---------------------------------------------------------------------------

#[pyclass]
struct CozoDbPy {
    db: Option<DbInstance>,
    callbacks: CallbackHandles,
}

#[pyclass]
struct CozoDbMulTx {
    tx: MultiTransaction,
}

impl CozoDbPy {
    /// Returns the open database or a "database closed" error.
    fn db(&self) -> PyResult<&DbInstance> {
        self.db.as_ref().ok_or_else(closed_err)
    }
}

#[pymethods]
impl CozoDbPy {
    #[new]
    #[pyo3(signature = (engine = "mem", path = None, options = None))]
    fn new(
        engine: Option<&str>,
        path: Option<&PyAny>,
        options: Option<&PyAny>,
    ) -> PyResult<Self> {
        let engine = engine.unwrap_or("mem");
        let path = match path {
            Some(p) => path_arg_to_string(p)?,
            None => String::new(),
        };
        let options = options_arg_to_string(options)?;
        match DbInstance::new(engine, &path, &options) {
            Ok(db) => Ok(Self {
                db: Some(db),
                callbacks: Default::default(),
            }),
            Err(err) => Err(CozoError::new_err(format!("{err:?}"))),
        }
    }

    fn __enter__(slf: PyRef<Self>) -> PyResult<PyRef<Self>> {
        slf.db()?;
        Ok(slf)
    }

    fn __exit__(
        &mut self,
        _exc_type: Option<&PyAny>,
        _exc_val: Option<&PyAny>,
        _exc_tb: Option<&PyAny>,
    ) -> bool {
        self.close();
        false
    }

    fn __repr__(&self) -> String {
        if self.db.is_some() {
            "<CozoDbPy open>".to_string()
        } else {
            "<CozoDbPy closed>".to_string()
        }
    }

    #[getter]
    fn closed(&self) -> bool {
        self.db.is_none()
    }

    #[pyo3(signature = (query, params = None, immutable = false))]
    pub fn run_script(
        &self,
        py: Python<'_>,
        query: &str,
        params: Option<&PyDict>,
        immutable: bool,
    ) -> PyResult<PyObject> {
        let db = self.db()?;
        let params = convert_params_opt(params)?;
        let mutability = if immutable {
            ScriptMutability::Immutable
        } else {
            ScriptMutability::Mutable
        };
        py.allow_threads(|| db.run_script(query, params, mutability))
            .map(|rows| named_rows_to_py(rows, py))
            .map_err(|e| report_to_pyerr(py, e, query))
    }

    /// Registers `callback(op, new_rows, old_rows)` for changes on relation `rel`.
    /// The callback runs on a dedicated thread, not on the rayon pool.
    /// `capacity` bounds the pending-event queue; `None` uses the engine default.
    #[pyo3(signature = (rel, callback, capacity = None))]
    pub fn register_callback(
        &self,
        rel: &str,
        callback: &PyAny,
        capacity: Option<usize>,
    ) -> PyResult<u32> {
        let db = self.db()?;
        ensure_callable(callback, "callback")?;
        let cb: Py<PyAny> = callback.into();
        let (id, ch) = db.register_callback(rel, capacity);
        let handle = std::thread::Builder::new()
            .name(format!("cozo-callback-{id}"))
            .spawn(move || {
                for (op, new, old) in ch {
                    Python::with_gil(|py| {
                        let op_py: PyObject = PyString::new(py, op.as_str()).into();
                        let new_py = rows_to_py_rows(new.rows, py);
                        let old_py = rows_to_py_rows(old.rows, py);
                        let args = PyTuple::new(py, [op_py, new_py, old_py]);
                        if let Err(err) = cb.as_ref(py).call1(args) {
                            // Keeps the Python traceback.
                            err.print(py);
                        }
                    })
                }
            })
            .map_err(|e| CozoError::new_err(e.to_string()))?;
        let tid = handle.thread().id();
        self.callbacks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, (tid, handle));
        Ok(id)
    }

    pub fn register_fixed_rule(
        &self,
        name: String,
        arity: usize,
        callback: &PyAny,
    ) -> PyResult<()> {
        let db = self.db()?;
        ensure_callable(callback, "callback")?;
        let cb: Py<PyAny> = callback.into();
        let rule_impl = SimpleFixedRule::new(
            arity,
            move |inputs: Vec<NamedRows>, options: BTreeMap<String, DataValue>| -> Result<_> {
                Python::with_gil(|py| -> Result<NamedRows> {
                    let fallback_headers = inputs
                        .first()
                        .map(|nr| nr.headers.clone())
                        .unwrap_or_default();
                    let py_inputs = PyList::new(
                        py,
                        inputs.into_iter().map(|nr| named_rows_to_py(nr, py)),
                    );
                    let py_opts = options_to_py(options, py).into_diagnostic()?;
                    let args = PyTuple::new(py, vec![PyObject::from(py_inputs), py_opts]);
                    let res = cb.as_ref(py).call1(args).into_diagnostic()?;
                    fixed_rule_result_to_named_rows(res, fallback_headers).into_diagnostic()
                })
            },
        );
        db.register_fixed_rule(name, rule_impl).map_err(report2py)
    }

    /// Returns `False` if the database is closed or the id is unknown.
    pub fn unregister_callback(&self, id: u32) -> bool {
        let removed = self.db.as_ref().is_some_and(|db| db.unregister_callback(id));
        if removed {
            join_callback(&self.callbacks, id);
        }
        removed
    }

    /// Names of the fixed rules currently registered on this database.
    pub fn get_fixed_rules(&self) -> PyResult<Vec<String>> {
        let db = self.db()?;
        Ok(db.get_fixed_rules().keys().cloned().collect())
    }

    /// Alias for `get_fixed_rules`.
    #[pyo3(name = "list_fixed_rules")]
    pub fn list_fixed_rules_alias(&self) -> PyResult<Vec<String>> {
        self.get_fixed_rules()
    }

    pub fn unregister_fixed_rule(&self, name: &str) -> PyResult<bool> {
        self.db()?.unregister_fixed_rule(name).map_err(report2py)
    }

    pub fn export_relations(&self, py: Python<'_>, relations: Vec<String>) -> PyResult<PyObject> {
        let db = self.db()?;
        let res = py
            .allow_threads(|| db.export_relations(relations.iter()))
            .map_err(report2py)?;
        let ret = PyDict::new(py);
        for (k, v) in res {
            ret.set_item(k, named_rows_to_py(v, py))?;
        }
        Ok(ret.into())
    }

    pub fn import_relations(&self, py: Python<'_>, data: &PyDict) -> PyResult<()> {
        let db = self.db()?;
        let mut arg = BTreeMap::new();
        for (k, v) in data.iter() {
            let k = k.extract::<String>()?;
            arg.insert(k, py_to_named_rows(v)?);
        }
        py.allow_threads(|| db.import_relations(arg))
            .map_err(report2py)
    }

    pub fn backup(&self, py: Python<'_>, path: &PyAny) -> PyResult<()> {
        let db = self.db()?;
        let path = path_arg_to_string(path)?;
        py.allow_threads(|| db.backup_db(path.as_str()))
            .map_err(report2py)
    }

    pub fn restore(&self, py: Python<'_>, path: &PyAny) -> PyResult<()> {
        let db = self.db()?;
        let path = path_arg_to_string(path)?;
        py.allow_threads(|| db.restore_backup(path.as_str()))
            .map_err(report2py)
    }

    pub fn import_from_backup(
        &self,
        py: Python<'_>,
        in_file: &PyAny,
        relations: Vec<String>,
    ) -> PyResult<()> {
        let db = self.db()?;
        let in_file = path_arg_to_string(in_file)?;
        py.allow_threads(|| db.import_from_backup(in_file.as_str(), &relations))
            .map_err(report2py)
    }

    /// Closes the database. Returns `True` if it was open.
    pub fn close(&mut self) -> bool {
        let was_open = self.db.take().is_some();
        join_all_callbacks(&self.callbacks);
        was_open
    }

    pub fn multi_transact(&self, write: bool) -> PyResult<CozoDbMulTx> {
        let db = self.db()?;
        Ok(CozoDbMulTx {
            tx: db.multi_transaction(write),
        })
    }
}

#[pymethods]
impl CozoDbMulTx {
    fn __enter__(slf: PyRef<Self>) -> PyRef<Self> {
        slf
    }

    /// Commits on clean exit, aborts if the block raised.
    fn __exit__(
        &self,
        exc_type: Option<&PyAny>,
        _exc_val: Option<&PyAny>,
        _exc_tb: Option<&PyAny>,
    ) -> PyResult<bool> {
        let raised = exc_type.is_some_and(|t| !t.is_none());
        if raised {
            let _ = self.tx.abort();
        } else {
            self.tx.commit().map_err(report2py)?;
        }
        Ok(false)
    }

    fn __repr__(&self) -> String {
        "<CozoDbMulTx>".to_string()
    }

    pub fn abort(&self) -> PyResult<()> {
        self.tx.abort().map_err(report2py)
    }

    pub fn commit(&self) -> PyResult<()> {
        self.tx.commit().map_err(report2py)
    }

    #[pyo3(signature = (query, params = None))]
    pub fn run_script(
        &self,
        py: Python<'_>,
        query: &str,
        params: Option<&PyDict>,
    ) -> PyResult<PyObject> {
        let params = convert_params_opt(params)?;
        py.allow_threads(|| self.tx.run_script(query, params))
            .map(|rows| named_rows_to_py(rows, py))
            .map_err(|e| report_to_pyerr(py, e, query))
    }
}

// ---------------------------------------------------------------------------
// Module-level functions
// ---------------------------------------------------------------------------

#[pyfunction]
#[pyo3(signature = (query, params = None, bindings = None))]
fn eval_expressions(
    py: Python<'_>,
    query: &str,
    params: Option<&PyDict>,
    bindings: Option<&PyDict>,
) -> PyResult<PyObject> {
    let params = convert_params_opt(params)?;
    let bindings = convert_params_opt(bindings)?;
    py.allow_threads(|| evaluate_expressions(query, &params, &bindings))
        .map(|v| value_to_py(v, py))
        .map_err(|e| report_to_pyerr(py, e, query))
}

#[pyfunction]
#[pyo3(signature = (query, params = None))]
fn variables(
    py: Python<'_>,
    query: &str,
    params: Option<&PyDict>,
) -> PyResult<BTreeSet<String>> {
    let params = convert_params_opt(params)?;
    get_variables(query, &params).map_err(|e| report_to_pyerr(py, e, query))
}

#[pymodule]
fn cozo_embedded(_py: Python<'_>, m: &PyModule) -> PyResult<()> {
    m.add_class::<CozoDbPy>()?;
    m.add_class::<CozoDbMulTx>()?;
    m.add("CozoError", _py.get_type_bound::<CozoError>())?;
    m.add(
        "DatabaseClosedError",
        _py.get_type_bound::<DatabaseClosedError>(),
    )?;
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    m.add_function(wrap_pyfunction!(eval_expressions, m)?)?;
    m.add_function(wrap_pyfunction!(variables, m)?)?;
    Ok(())
}