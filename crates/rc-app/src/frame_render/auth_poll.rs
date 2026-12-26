//! Asynchronous Microsoft/Realms authentication worker event polling.

use crate::*;

impl App {
    pub(super) fn poll_auth_worker_events(&mut self) {
        while let Some(ev) = self.auth_worker.try_recv() {
            match ev {
                crate::auth_worker::AuthEvent::Status(msg) => {
                    self.vanilla_modals.realms_status = msg;
                }
                crate::auth_worker::AuthEvent::DeviceCode {
                    verification_uri,
                    user_code,
                } => {
                    self.set_toast(format!("设备码: {user_code}"));
                    self.vanilla_modals.realms_device_code = Some((verification_uri, user_code));
                }
                crate::auth_worker::AuthEvent::LoggedIn(session) => {
                    self.active_username = session.username.clone();
                    self.vanilla_modals
                        .set_microsoft_profile(session.username.clone(), session.uuid.clone());
                    self.vanilla_modals.realms_session = session;
                    self.vanilla_modals.realms_device_code = None;
                    self.vanilla_modals.realms_auth_step = None;
                    self.set_toast(format!("Microsoft 正版登录成功: {}", self.active_username));
                }
                crate::auth_worker::AuthEvent::AccountsUpdated {
                    accounts,
                    active_uuid,
                } => {
                    self.vanilla_modals.saved_accounts = accounts;
                    self.vanilla_modals.active_account_uuid = active_uuid;
                }
                crate::auth_worker::AuthEvent::ReauthRequired(msg) => {
                    self.vanilla_modals.realms_status = msg.clone();
                    self.set_toast(msg);
                }
                #[cfg(feature = "realms")]
                crate::auth_worker::AuthEvent::RealmsListed(list) => {
                    self.vanilla_modals.realms_list = list;
                    self.vanilla_modals.realms_auth_step = None;
                }
                #[cfg(feature = "realms")]
                crate::auth_worker::AuthEvent::RealmJoinReady(endpoint) => {
                    self.vanilla_modals.realms_auth_step = None;
                    self.clear_session_data(true);
                    self.net = Some(NetBridge::spawn_with_session(
                        endpoint.host.clone(),
                        endpoint.port,
                        self.vanilla_modals.realms_session.username.clone(),
                        None,
                        rc_proto::ServerEdition::Java,
                        std::collections::HashMap::new(),
                        self.active_mojang_session(),
                    ));
                    self.set_screen(ScreenState::InGame);
                    self.set_toast(format!("正在连接官方 Realm: {}", endpoint.name));
                }
                crate::auth_worker::AuthEvent::Error(err) => {
                    self.vanilla_modals.realms_auth_step = None;
                    self.vanilla_modals.realms_status = err.clone();
                    self.set_toast(err);
                }
            }
        }
    }
}
