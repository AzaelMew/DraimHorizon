fn claim_borders_chat_local(content: &Text, source: ChatSource) {
    if source == ChatSource::Client {
        mod_draimhorizon::public_chat::local(&content.plain());
    }
}
