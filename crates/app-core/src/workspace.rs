use std::{
    io,
    path::{Path, PathBuf},
    sync::Arc,
};

use ::thumbs::Thumbs;
use domain::{CueTiming, EditError, Plan, PlanEdit, ShowInfo};
use plan_store::{Autosave, FileError, FileErrorCode, ImportReport, Snapshot};
use serde::Serialize;
use ts_rs::TS;

use crate::ThumbStore;

const MAX_UNDO: usize = 200;

/// Kế hoạch đang mở, lịch sử hoàn tác và bản sao lưu của nó.
pub struct Workspace {
    document: Option<Document>,
    /// Ảnh của kế hoạch đang mở nằm chung chỗ với ảnh đọc từ vMix.
    thumbs: Arc<ThumbStore>,
    /// Kế hoạch con đã đọc, chờ người dùng chọn vị trí nối.
    module: Option<(Plan, Thumbs)>,
    /// Đang phát thì không được đổi thứ tự, thêm, bớt cue hay thay kế hoạch (BR-07).
    playing: bool,
    autosave: Autosave,
    /// Việc chưa lưu của lần chạy trước, chờ người dùng quyết định.
    recovered: Option<Snapshot>,
    revision: u32,
    autosaved: u32,
}

struct Document {
    plan: Arc<Plan>,
    /// Bản đang nằm trong file. `None` nếu chưa lưu lần nào.
    saved: Option<Arc<Plan>>,
    path: Option<PathBuf>,
    undo: Vec<Arc<Plan>>,
    redo: Vec<Arc<Plan>>,
}

#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PlanView {
    pub revision: u32,
    pub plan: Option<Arc<Plan>>,
    /// Giờ của từng cue, cùng thứ tự với `plan.cues`.
    pub timing: Vec<CueTiming>,
    pub total: u32,
    pub path: Option<PathBuf>,
    pub dirty: bool,
    pub can_undo: bool,
    pub can_redo: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Recovery {
    pub name: String,
    pub path: Option<PathBuf>,
    #[ts(type = "number")]
    pub saved_at: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct ModuleView {
    pub name: String,
    pub cues: usize,
    /// Tổng thời lượng, tính bằng giây.
    pub total: u32,
    /// Có khi file là `.dplan`.
    pub report: Option<ImportReport>,
}

/// Đọc `.rmplan` hoặc `.dplan`.
fn read(path: &Path) -> Result<(Plan, Thumbs, Option<ImportReport>), FileError> {
    let old_format = path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("dplan"));
    if !old_format {
        let (plan, thumbs) = plan_store::load(path)?;
        return Ok((plan, thumbs, None));
    }
    let bytes = std::fs::read(path)?;
    let (plan, report, thumbs) = plan_store::import(&String::from_utf8_lossy(&bytes))?;
    Ok((plan, thumbs, Some(report)))
}

fn same_order(a: &Plan, b: &Plan) -> bool {
    let ids = |plan: &Plan| plan.cues.iter().map(|c| c.id.clone()).collect::<Vec<_>>();
    a.cues.len() == b.cues.len() && ids(a) == ids(b)
}

impl Document {
    fn new(plan: Plan, path: Option<PathBuf>, saved: bool) -> Self {
        let plan = Arc::new(plan);
        Self {
            saved: saved.then(|| plan.clone()),
            plan,
            path,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    /// Đổi sang bản mới và ghi một bước hoàn tác.
    fn commit(&mut self, next: Plan) {
        let previous = std::mem::replace(&mut self.plan, Arc::new(next));
        if self.undo.len() == MAX_UNDO {
            self.undo.remove(0);
        }
        self.undo.push(previous);
        self.redo.clear();
    }

    /// Hoàn tác về đúng bản đã lưu thì coi như không có thay đổi.
    fn dirty(&self) -> bool {
        !self
            .saved
            .as_ref()
            .is_some_and(|saved| Arc::ptr_eq(saved, &self.plan))
    }
}

impl Workspace {
    pub fn new(folder: &Path, thumbs: Arc<ThumbStore>) -> Self {
        let autosave = Autosave::new(folder);
        Self {
            document: None,
            thumbs,
            module: None,
            playing: false,
            recovered: autosave.read(),
            autosave,
            revision: 0,
            autosaved: 0,
        }
    }

    pub fn view(&self) -> PlanView {
        let document = self.document.as_ref();
        let plan = document.map(|d| d.plan.clone());
        PlanView {
            revision: self.revision,
            timing: plan.as_ref().map(|p| p.timing()).unwrap_or_default(),
            total: plan.as_ref().map_or(0, |p| p.total()),
            plan,
            path: document.and_then(|d| d.path.clone()),
            dirty: self.dirty(),
            can_undo: document.is_some_and(|d| !d.undo.is_empty()),
            can_redo: document.is_some_and(|d| !d.redo.is_empty()),
        }
    }

    /// Gọi trước mỗi thao tác.
    pub fn set_playing(&mut self, playing: bool) {
        self.playing = playing;
    }

    pub fn dirty(&self) -> bool {
        self.document.as_ref().is_some_and(Document::dirty)
    }

    pub fn plan(&self) -> Option<Arc<Plan>> {
        self.document.as_ref().map(|d| d.plan.clone())
    }

    pub fn create(&mut self, name: &str, info: ShowInfo) -> Result<(), EditError> {
        if self.playing {
            return Err(EditError::Playing);
        }
        let mut plan = Plan::new("").apply(PlanEdit::Rename { name: name.into() })?;
        plan.info = info;
        self.replace(Some(Document::new(plan, None, false)), Thumbs::new());
        Ok(())
    }

    /// Mở `.rmplan` hoặc nhập `.dplan`. File nhập vào là kế hoạch mới chưa lưu,
    /// nên file gốc không bao giờ bị ghi đè.
    pub fn open(&mut self, path: &Path) -> Result<Option<ImportReport>, FileError> {
        if self.playing {
            return Err(FileErrorCode::Playing.into());
        }
        let (plan, thumbs, report) = read(path)?;
        let document = match report {
            None => Document::new(plan, Some(path.into()), true),
            Some(_) => Document::new(plan, None, false),
        };
        self.replace(Some(document), thumbs);
        Ok(report)
    }

    /// Đọc kế hoạch con và giữ lại, chưa đổi gì trong kế hoạch đang mở.
    pub fn read_module(&mut self, path: &Path) -> Result<ModuleView, FileError> {
        let (plan, thumbs, report) = read(path)?;
        let view = ModuleView {
            name: plan.name.clone(),
            cues: plan.cues.len(),
            total: plan.total(),
            report,
        };
        self.module = Some((plan, thumbs));
        Ok(view)
    }

    /// Nối kế hoạch con vừa đọc vào vị trí `at`, là một bước hoàn tác.
    /// Trả về mã cue đầu tiên của phần mới.
    pub fn insert_module(&mut self, at: usize) -> Option<String> {
        if self.playing {
            return None;
        }
        let document = self.document.as_mut()?;
        let (module, thumbs) = self.module.take()?;
        if module.cues.is_empty() {
            return None;
        }
        let next = document.plan.with_module(at, &module);
        let first = next.cues[at.min(document.plan.cues.len())].id.clone();
        self.thumbs.add_plan(thumbs);
        document.commit(next);
        self.changed();
        Some(first)
    }

    /// Lưu vào file đang mở, hoặc vào `path` nếu có. Trả về nơi đã lưu.
    pub fn save(&mut self, path: Option<PathBuf>) -> Result<PathBuf, FileError> {
        let missing = || FileError::from(io::Error::from(io::ErrorKind::NotFound));
        let document = self.document.as_mut().ok_or_else(missing)?;
        let mut path = path.or_else(|| document.path.clone()).ok_or_else(missing)?;
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case(plan_store::EXTENSION))
        {
            path.as_mut_os_string().push(".");
            path.as_mut_os_string().push(plan_store::EXTENSION);
        }
        // Ảnh vừa đọc từ vMix được ưu tiên, và đi theo file để mở ở máy khác vẫn thấy.
        let thumbs = self.thumbs.collect(document.plan.input_keys());
        plan_store::save(&path, &document.plan, &thumbs).map_err(|mut error| {
            // Khi ghi, "không tìm thấy" nghĩa là ổ đĩa hay thư mục đã mất, không phải mất file.
            if error.code == FileErrorCode::NotFound {
                error.code = FileErrorCode::Other;
            }
            error
        })?;
        document.saved = Some(document.plan.clone());
        document.path = Some(path.clone());
        self.thumbs.add_plan(thumbs);
        self.changed();
        self.autosave.clear();
        Ok(path)
    }

    pub fn close(&mut self) {
        if self.playing {
            return;
        }
        self.replace(None, Thumbs::new());
    }

    /// Trả về mã của cue vừa chèn, nếu có.
    pub fn edit(&mut self, edit: PlanEdit) -> Result<Option<String>, EditError> {
        let document = self.document.as_mut().ok_or(EditError::CueNotFound)?;
        let inserted = match &edit {
            PlanEdit::InsertCue { at, .. } => Some((*at).min(document.plan.cues.len())),
            _ => None,
        };
        let next = document.plan.apply(edit)?;
        if self.playing && !same_order(&next, &document.plan) {
            return Err(EditError::Playing);
        }
        let inserted = inserted.map(|index| next.cues[index].id.clone());
        if next != *document.plan {
            document.commit(next);
            self.changed();
        }
        Ok(inserted)
    }

    pub fn undo(&mut self) -> Result<(), EditError> {
        if let Some(document) = &mut self.document
            && let Some(previous) = document.undo.pop()
        {
            if self.playing && !same_order(&previous, &document.plan) {
                document.undo.push(previous);
                return Err(EditError::Playing);
            }
            let current = std::mem::replace(&mut document.plan, previous);
            document.redo.push(current);
            self.changed();
        }
        Ok(())
    }

    pub fn redo(&mut self) -> Result<(), EditError> {
        if let Some(document) = &mut self.document
            && let Some(next) = document.redo.pop()
        {
            if self.playing && !same_order(&next, &document.plan) {
                document.redo.push(next);
                return Err(EditError::Playing);
            }
            let current = std::mem::replace(&mut document.plan, next);
            document.undo.push(current);
            self.changed();
        }
        Ok(())
    }

    /// Gọi đều đặn. Chỉ ghi khi có thay đổi mới từ lần sao lưu trước (FR-03).
    pub fn autosave(&mut self, now_ms: u64) -> io::Result<()> {
        let Some(document) = &self.document else {
            return Ok(());
        };
        if !document.dirty() || self.autosaved == self.revision {
            return Ok(());
        }
        self.autosave.write(&Snapshot {
            path: document.path.clone(),
            saved_at: now_ms,
            plan: Plan::clone(&document.plan),
        })?;
        self.autosaved = self.revision;
        Ok(())
    }

    pub fn recovery(&self) -> Option<Recovery> {
        self.recovered.as_ref().map(|r| Recovery {
            name: r.plan.name.clone(),
            path: r.path.clone(),
            saved_at: r.saved_at,
        })
    }

    /// Mở lại việc chưa lưu. Bản sao lưu còn trên đĩa đến khi người dùng lưu.
    pub fn restore(&mut self) {
        if self.playing {
            return;
        }
        if let Some(snapshot) = self.recovered.take() {
            // Bản sao lưu không chứa ảnh. Lấy lại từ file gốc nếu còn.
            let thumbs = snapshot.path.as_deref().and_then(|p| read(p).ok());
            self.thumbs
                .set_plan(thumbs.map_or_else(Thumbs::new, |t| t.1));
            self.document = Some(Document::new(snapshot.plan, snapshot.path, false));
            self.changed();
            self.autosaved = self.revision;
        }
    }

    pub fn discard_recovery(&mut self) {
        self.recovered = None;
        self.autosave.clear();
    }

    fn replace(&mut self, document: Option<Document>, thumbs: Thumbs) {
        self.document = document;
        self.module = None;
        self.thumbs.set_plan(thumbs);
        self.changed();
        // Chưa trả lời câu hỏi khôi phục thì không được xóa bản sao lưu.
        if self.recovered.is_none() {
            self.autosave.clear();
        }
    }

    fn changed(&mut self) {
        self.revision += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::{Cue, CueItem, ItemBody};

    fn insert(name: &str) -> PlanEdit {
        PlanEdit::InsertCue {
            at: 99,
            cue: Cue {
                name: name.into(),
                length: 60,
                items: vec![CueItem::new("Nhắc MC", ItemBody::Text)],
                ..Default::default()
            },
        }
    }

    fn workspace(folder: &Path) -> Workspace {
        Workspace::new(folder, Arc::default())
    }

    fn opened(folder: &Path) -> Workspace {
        let mut w = workspace(folder);
        w.create("Bản tin", ShowInfo::default()).unwrap();
        w
    }

    #[test]
    fn undo_brings_back_a_deleted_cue_with_its_commands() {
        let dir = tempfile::tempdir().unwrap();
        let mut w = opened(dir.path());
        let id = w.edit(insert("Mở màn")).unwrap().unwrap();
        let before = w.plan().unwrap();
        w.edit(PlanEdit::DeleteCue { id }).unwrap();
        assert_eq!(w.view().total, 0);
        w.undo().unwrap();
        assert_eq!(w.plan().unwrap(), before);
        assert_eq!(w.plan().unwrap().cues[0].items.len(), 1);
        w.redo().unwrap();
        assert!(w.plan().unwrap().cues.is_empty());
        assert!(!w.view().can_redo);
    }

    #[test]
    fn remembers_at_least_100_steps_and_ignores_empty_edits() {
        let dir = tempfile::tempdir().unwrap();
        let mut w = opened(dir.path());
        for i in 0..150 {
            w.edit(insert(&format!("Cue {i}"))).unwrap();
        }
        let same = PlanEdit::Rename {
            name: "Bản tin".into(),
        };
        w.edit(same).unwrap();
        for _ in 0..150 {
            w.undo().unwrap();
        }
        assert!(w.plan().unwrap().cues.is_empty());
        assert!(!w.view().can_undo);
    }

    #[test]
    fn dirty_follows_the_saved_version() {
        let dir = tempfile::tempdir().unwrap();
        let mut w = opened(&dir.path().join("cấu hình"));
        assert!(w.dirty());
        let path = w.save(Some(dir.path().join("Bản tin 28.12"))).unwrap();
        assert_eq!(path, dir.path().join("Bản tin 28.12.rmplan"));
        assert!(!w.dirty());
        w.edit(insert("A")).unwrap();
        assert!(w.dirty());
        w.undo().unwrap();
        assert!(!w.dirty(), "hoàn tác về bản đã lưu");
        w.redo().unwrap();
        w.save(None).unwrap();
        let before = w.plan().unwrap();
        w.close();
        assert!(w.view().plan.is_none());
        assert_eq!(w.open(&path).unwrap(), None);
        assert_eq!(w.plan().unwrap(), before);
    }

    #[test]
    fn a_failed_open_keeps_the_current_plan() {
        let dir = tempfile::tempdir().unwrap();
        let mut w = opened(dir.path());
        w.edit(insert("A")).unwrap();
        assert!(w.open(&dir.path().join("không có.rmplan")).is_err());
        assert_eq!(w.plan().unwrap().cues.len(), 1);
    }

    #[test]
    fn importing_never_points_at_the_old_file() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("cũ.DPLAN");
        std::fs::write(&old, "name: Cũ\ncues:\n  - live_grafik: A\n    laenge: 5\n").unwrap();
        let mut w = workspace(dir.path());
        assert_eq!(w.open(&old).unwrap().unwrap().cues, 1);
        assert!(w.dirty());
        assert_eq!(w.view().path, None);
        assert!(w.save(None).is_err());
    }

    #[test]
    fn a_crash_loses_at_most_the_last_minute() {
        let dir = tempfile::tempdir().unwrap();
        let mut w = opened(dir.path());
        w.edit(insert("Trước sự cố")).unwrap();
        w.autosave(1000).unwrap();
        drop(w);

        let mut w = workspace(dir.path());
        assert_eq!(w.recovery().unwrap().saved_at, 1000);
        // Lỡ mở kế hoạch khác trước khi trả lời thì vẫn còn cơ hội khôi phục.
        w.create("Khác", ShowInfo::default()).unwrap();
        assert!(workspace(dir.path()).recovery().is_some());
        w.restore();
        assert_eq!(w.plan().unwrap().cues[0].name, "Trước sự cố");
        assert!(w.dirty());
        assert!(w.recovery().is_none());
        assert!(
            workspace(dir.path()).recovery().is_some(),
            "chưa lưu thì bản sao còn nguyên"
        );
        w.save(Some(dir.path().join("a.rmplan"))).unwrap();
        assert!(workspace(dir.path()).recovery().is_none());
    }

    #[test]
    fn a_module_is_one_undo_step_with_new_ids() {
        let dir = tempfile::tempdir().unwrap();
        let key = "a-1";
        let picture: ::thumbs::Thumb = [0xff, 0xd8, 0xff, 1].as_slice().into();
        let mut part = Plan::new("Tiết mục");
        for name in ["X", "Y"] {
            let input = domain::InputRef {
                key: key.into(),
                ..Default::default()
            };
            let cue = Cue {
                name: name.into(),
                length: 30,
                items: vec![CueItem::new("", ItemBody::vmix("Cut", Some(input)))],
                ..Default::default()
            };
            part.cues.push(cue.into());
        }
        let path = dir.path().join("tiết mục.rmplan");
        let thumbs = Thumbs::from([(key.to_owned(), picture.clone())]);
        plan_store::save(&path, &part, &thumbs).unwrap();

        let mut w = opened(dir.path());
        assert_eq!(w.insert_module(0), None, "chưa đọc file nào");
        w.edit(insert("A")).unwrap();
        w.edit(insert("B")).unwrap();
        let names = |w: &Workspace| {
            let plan = w.plan().unwrap();
            plan.cues.iter().map(|c| c.name.clone()).collect::<String>()
        };
        for _ in 0..2 {
            let view = w.read_module(&path).unwrap();
            assert_eq!((view.cues, view.total), (2, 60));
            let first = w.insert_module(1).unwrap();
            assert_eq!(w.plan().unwrap().cues[1].id, first);
        }
        assert_eq!(names(&w), "AXYXYB");
        let plan = w.plan().unwrap();
        let ids: std::collections::BTreeSet<_> = plan
            .cues
            .iter()
            .flat_map(|c| c.items.iter().map(|i| &i.id).chain([&c.id]))
            .collect();
        assert_eq!(ids.len(), 6 + 6, "nối hai lần vẫn không trùng mã");
        w.undo().unwrap();
        assert_eq!(names(&w), "AXYB");

        // Ảnh của kế hoạch con đi theo khi lưu.
        let saved = w.save(Some(dir.path().join("b.rmplan"))).unwrap();
        w.close();
        assert_eq!(w.thumbs.get(key), None);
        w.open(&saved).unwrap();
        assert_eq!(w.thumbs.get(key), Some(picture));
    }

    #[test]
    fn order_is_locked_while_playing() {
        let dir = tempfile::tempdir().unwrap();
        let mut w = opened(dir.path());
        let first = w.edit(insert("Mở màn")).unwrap().unwrap();
        w.edit(insert("Kết")).unwrap();
        w.set_playing(true);
        let blocked = [
            insert("Chen ngang"),
            PlanEdit::MoveCue {
                id: first.clone(),
                to: 1,
            },
            PlanEdit::DeleteCue { id: first.clone() },
        ];
        for edit in blocked {
            assert_eq!(w.edit(edit), Err(EditError::Playing));
        }
        // Hoàn tác việc thêm cue cũng là bớt cue. Bị từ chối thì bước đó vẫn còn.
        assert_eq!(w.undo(), Err(EditError::Playing));
        assert_eq!(
            w.create("Khác", ShowInfo::default()),
            Err(EditError::Playing)
        );
        assert!(w.open(Path::new("khac.rmplan")).is_err());
        w.close();
        assert_eq!(w.plan().unwrap().cues.len(), 2);

        // Chế độ chờ và nội dung thì sửa và hoàn tác được.
        let after = domain::AfterCue::WaitGo;
        w.edit(PlanEdit::SetAfter { id: first, after }).unwrap();
        assert_eq!(w.plan().unwrap().cues[0].after, after);
        w.undo().unwrap();
        w.set_playing(false);
        w.undo().unwrap();
        assert_eq!(w.plan().unwrap().cues.len(), 1);
    }
}
