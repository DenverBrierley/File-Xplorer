use windows::{
    core::{factory, Interface, Result, HSTRING},
    ApplicationModel::DataTransfer::*,
    Foundation::TypedEventHandler,
    Storage::{IStorageItem, StorageFile},
    Win32::UI::{Input::KeyboardAndMouse::GetActiveWindow, Shell::IDataTransferManagerInterop},
};
use windows_collections::IIterable;
pub struct Share(DataTransferManager, i64);
impl Drop for Share {
    fn drop(&mut self) {
        let _ = self.0.RemoveDataRequested(self.1);
    }
}
pub fn show(paths: Vec<std::path::PathBuf>) -> Result<Share> {
    let interop = factory::<DataTransferManager, IDataTransferManagerInterop>()?;
    let hwnd = unsafe { GetActiveWindow() };
    let mgr: DataTransferManager = unsafe { interop.GetForWindow(hwnd)? };
    let handler =
        TypedEventHandler::<DataTransferManager, DataRequestedEventArgs>::new(move |_, args| {
            let request = args.ok()?.Request()?;
            let deferral = request.GetDeferral()?;
            let paths = paths.clone();
            std::thread::spawn(move || {
                let result = (|| -> Result<()> {
                    let data = request.Data()?;
                    data.Properties()?
                        .SetTitle(&HSTRING::from("File Xplorer"))?;
                    let mut files = Vec::new();
                    for p in paths {
                        let f = StorageFile::GetFileFromPathAsync(&HSTRING::from(p.as_path()))?
                            .join()?;
                        files.push(Some(f.cast::<IStorageItem>()?));
                    }
                    let items: IIterable<IStorageItem> = files.into();
                    data.SetStorageItemsReadOnly(&items)
                })();
                if let Err(e) = result {
                    let _ = request.FailWithDisplayText(&HSTRING::from(e.to_string()));
                }
                let _ = deferral.Complete();
            });
            Ok(())
        });
    let token = mgr.DataRequested(&handler)?;
    let session = Share(mgr, token);
    unsafe { interop.ShowShareUIForWindow(hwnd)? };
    Ok(session)
}
