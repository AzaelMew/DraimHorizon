impl super::Game<'_> {
    pub(in crate::game) fn draimhorizons_send_carried(&self) {
        self.remote_send_carried();
    }
    pub(in crate::game) fn draimhorizons_use_block(&mut self, hit: crate::game::Hit) -> bool {
        let saved = self.forced_hit.replace(hit);
        let used = self.remote_use_item_on(horizon_client::first_person::Hand::Main);
        self.forced_hit = saved;
        used
    }
}
