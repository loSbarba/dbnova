use super::*;

mod connection;
mod transfer;
mod password;
mod database;
mod general;

impl App {
    pub(super) fn dialogs(&mut self, ctx: &egui::Context) {
        let p = self.p;
        self.structure_dialogs(ctx);
        if !self.dialog_wizard(ctx, p) {
            return;
        }
        self.dialog_confirm_delete(ctx, p);
        self.cert_dialogs(ctx);
        self.plain_dialog(ctx);
        self.ssh_key_dialog(ctx);
        self.licenses_window(ctx);
        self.dialog_diagnostics(ctx, p);
        self.dialog_dbeaver_import(ctx, p);
        self.dialog_dbeaver_summary(ctx, p);
        self.dialog_risk_confirm(ctx, p);
        self.dialog_value(ctx, p);
        self.dialog_about(ctx, p);
        self.dialog_preferences(ctx, p);
        self.dialog_drivers(ctx, p);
        self.dialog_create_db(ctx, p);
        self.dialog_import_data(ctx, p);
        self.dialog_snippet(ctx, p);
        self.dialog_conn_export(ctx, p);
        self.dialog_conn_import_password(ctx, p);
        self.dialog_conn_import(ctx, p);
        self.dialog_folder_edit(ctx, p);
        self.dialog_folder_delete(ctx, p);
        self.dialog_password(ctx, p);
        self.dialog_ssh_password(ctx, p);
        self.dialog_unlock(ctx, p);
        self.dialog_unsaved_passwords(ctx, p);
        self.dialog_master_password(ctx, p);
        self.dialog_create_user(ctx, p);
        self.dialog_drop_obj(ctx, p);
        self.dialog_rename(ctx, p);
        self.dialog_toasts(ctx, p);
    }
}
