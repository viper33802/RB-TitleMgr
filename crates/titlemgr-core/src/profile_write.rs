//! Applies a [`catalog::Plan`] to profile.data as one all-or-nothing step:
//!
//! 1. guards: a profile.data is open, writable, and unchanged since the app opened it;
//! 2. the session's "before" backup snapshot (first change of the app session only);
//! 3. all inserts/updates in one VistaDB write transaction;
//! 4. `vistadb3::apply_journaled` (undo journal, so a crash rolls back to before the step);
//! 5. re-open and read every written row back through its index.

use vistadb3::{Database, Value};

use crate::{
    backups::ensure_session_backup,
    catalog::{Op, Plan},
    data::fingerprint,
    session, Ctx, DataFile,
};

type Res<T> = Result<T, String>;

pub(crate) fn check_writable(path: &str, what: &str) -> Res<()> {
    if path.trim().is_empty() {
        return Err(format!("no {what} is selected (Settings)"));
    }
    let m = std::fs::metadata(path).map_err(|e| format!("{what}: {e}"))?;
    if m.permissions().readonly() {
        return Err(format!("{what} is read-only; make the file writable and try again"));
    }
    Ok(())
}

pub(crate) fn apply_plan(cx: &Ctx, plan: &Plan) -> Res<()> {
    let path = cx.settings().profile_path;
    check_writable(&path, "profile.data")?;
    cx.gated(&[DataFile::Profile], || write_plan(cx, &path, plan))?;
    session::log(cx, &plan.result.summary)?;
    Ok(())
}

fn write_plan(cx: &Ctx, path: &str, plan: &Plan) -> Res<()> {
    let state = &cx.state;
    {
        let st = state.read().map_err(|e| e.to_string())?;
        if st.db.is_none() {
            return Err("profile.data is not open (Settings > Data files > Save & open)".into());
        }
        if cx.detect_outside_changes() && st.profile_fp != fingerprint(path) {
            return Err("profile.data was changed by another program (or replaced) since the app opened it; open it again first (Settings > Data files > Save & open)".into());
        }
    }
    ensure_session_backup(cx)?;

    let mut st = state.write().map_err(|e| e.to_string())?;
    let changes = {
        let db = st.db.as_ref().ok_or("profile.data is not open (Settings > Data files > Save & open)")?;
        let mut tx = db.begin_write();
        for op in &plan.ops {
            match op {
                Op::Insert { table, values, .. } => {
                    tx.insert(table, values).map_err(|e| format!("{}: {e}", op.describe()))?;
                }
                Op::Update { table, key, values } => tx.update(table, key, values).map_err(|e| format!("{}: {e}", op.describe()))?,
                Op::Delete { table, key } => tx.delete(table, key).map_err(|e| format!("{}: {e}", op.describe()))?,
            }
        }
        tx.finish()
    };
    // release the memory map before writing (Windows cannot resize a mapped file)
    st.db = None;
    let written = vistadb3::apply_journaled(path, &changes);
    if let Err(e) = written {
        // a failed write is rolled back from the journal before re-opening
        let _ = vistadb3::recover(path);
        st.db = Database::open(path).ok();
        st.profile_fp = fingerprint(path);
        return Err(format!("writing profile.data failed, nothing was changed: {e}"));
    }
    let db = Database::open(path).map_err(|e| format!("profile.data could not be re-opened after the write: {e}"))?;
    let check = verify(&db, &plan.ops);
    st.db = Some(db);
    st.profile_fp = fingerprint(path);
    st.load_title_names();
    drop(st);
    check.map_err(|e| format!("{e}. The change was written but does not read back correctly; restore the last backup (Settings > Backups)."))
}

/// Every written row must be found through its key index with the value we wrote; deleted rows
/// must be gone.
fn verify(db: &Database, ops: &[Op]) -> Res<()> {
    for op in ops {
        let (Op::Insert { table, key, values } | Op::Update { table, key, values }) = op else {
            let Op::Delete { table, key } = op else { unreachable!() };
            let t = db.table(table).ok_or_else(|| format!("table {table} missing after write"))?;
            if db.find_by_key(t, key).map_err(|e| e.to_string())?.is_some() {
                return Err(format!("{table} {key} is still there after the delete"));
            }
            continue;
        };
        let t = db.table(table).ok_or_else(|| format!("table {table} missing after write"))?;
        let row = db.find_by_key(t, key).map_err(|e| e.to_string())?.ok_or_else(|| format!("{table} {key} not found after write"))?;
        for (col, want) in values {
            let i = t.columns.iter().position(|c| c.name.eq_ignore_ascii_case(col)).ok_or("column missing")?;
            let same = match (want, &row.values[i]) {
                (Value::Int(a), Value::Int(b)) => a == b,
                (a, b) => a == b,
            };
            if !same {
                return Err(format!("{table} {key}.{col} reads back differently"));
            }
        }
    }
    Ok(())
}
