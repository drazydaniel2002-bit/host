use std::borrow::Cow;

use pumpkin_config::{ENGINE_NAME, ENGINE_SOURCE};
use pumpkin_data::packet::CURRENT_MC_VERSION;
use pumpkin_util::{
    PermissionLvl,
    permission::{Permission, PermissionDefault, PermissionRegistry},
    text::{TextComponent, click::ClickEvent, color::NamedColor, hover::HoverEvent},
};
use pumpkin_world::CURRENT_BEDROCK_MC_VERSION;

use crate::{
    GIT_HASH, GIT_HASH_FULL,
    command::{
        argument_builder::{ArgumentBuilder, command},
        context::command_context::CommandContext,
        node::{CommandExecutor, CommandExecutorResult, dispatcher::CommandDispatcher},
    },
};

const DESCRIPTION: &str = "Shows the version of the server.";
const PERMISSION: &str = "pumpkin:command.version";

struct Executor;

impl CommandExecutor for Executor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let version = format!("{ENGINE_NAME} {} ({GIT_HASH})", env!("CARGO_PKG_VERSION"));
        let game = format!(
            "\nMinecraft Java {CURRENT_MC_VERSION} · Bedrock {CURRENT_BEDROCK_MC_VERSION}\n"
        );
        let msg = TextComponent::text("")
            .add_child(
                TextComponent::text(version.clone())
                    .hover_event(HoverEvent::show_text(TextComponent::text(GIT_HASH_FULL)))
                    .click_event(ClickEvent::CopyToClipboard {
                        value: Cow::from(version),
                    })
                    .color_named(NamedColor::LightPurple),
            )
            .add_child(TextComponent::text(game).color_named(NamedColor::White))
            .add_child(
                TextComponent::text("GPL-3.0")
                    .hover_event(HoverEvent::show_text(TextComponent::text(ENGINE_SOURCE)))
                    .click_event(ClickEvent::OpenUrl {
                        url: Cow::from(ENGINE_SOURCE),
                    })
                    .color_named(NamedColor::Gray),
            );
        context.source.send_message(msg);
        Ok(1)
    }
}

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Zero),
    ));
    dispatcher.register_with_aliases(
        command("version", DESCRIPTION)
            .requires(PERMISSION)
            .executes(Executor),
        &["majestic"],
    );
}
