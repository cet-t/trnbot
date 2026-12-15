use serenity::model::channel::ReactionType;
use serenity::{client::FullEvent, model::application::Interaction, prelude::Context};

use crate::commands::quiz;
use crate::common::{calcable, is_me, mentioned};
use crate::string_calculator::lexer::Lexer;
use crate::string_calculator::parser::Parser;

pub async fn event_handler(ctx: &Context, event_type: &FullEvent) -> anyhow::Result<()> {
    match event_type {
        FullEvent::Message { new_message }
            if !is_me(new_message.author.id) && mentioned(new_message, ctx) =>
        {
            new_message
                .react(&ctx.http, ReactionType::Unicode("❤️".to_owned()))
                .await?;
        }
        FullEvent::Message { new_message }
            if !is_me(new_message.author.id) && calcable(new_message, ctx) =>
        {
            fn parse(input: &str) -> f64 {
                let mut lexer = Lexer::new(input);
                let binding = lexer.get_tokens();
                let mut parser = Parser::new(&binding);
                parser.parse_expression()
            }

            let content = new_message.content_safe(ctx);
            let res = parse(&content[0..(content.len() - 1)]);
            new_message.reply(&ctx, format!("{res}")).await?;
        }
        FullEvent::InteractionCreate {
            interaction: Interaction::Component(component),
        } if quiz::is_quiz_button(&component.data.custom_id) => {
            let ctx = ctx.clone();
            let component = component.clone();
            tokio::spawn(async move {
                if let Err(e) = quiz::handle_component_interaction(ctx, component).await {
                    eprintln!("{e:#}");
                }
            });
        }
        _ => {}
    }

    Ok(())
}
