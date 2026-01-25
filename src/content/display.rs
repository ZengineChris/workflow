use super::storage::{self, Comment, ContentPaths};
use crate::error::Result;
use crate::taskwarrior::Task;

/// Display content for a task
pub fn display_content(
    task: &Task,
    paths: &ContentPaths,
    body_only: bool,
    comments_only: bool,
) -> Result<()> {
    let body = storage::load_body(paths)?;
    let comments = storage::load_comments(paths)?;

    // Header
    println!("{}", "=".repeat(60));
    println!("{}", task.description);
    if let Some(url) = &task.remote_url {
        println!("{}", url);
    }
    println!("{}", "=".repeat(60));
    println!();

    // Body
    if !comments_only {
        println!("## Description\n");
        if body.is_empty() {
            println!("(no description)");
        } else {
            println!("{}", body);
        }
        println!();
    }

    // Comments
    if !body_only {
        println!("{}", "-".repeat(60));
        println!("## Comments ({})\n", comments.len());

        if comments.is_empty() {
            println!("(no comments)");
        } else {
            for comment in &comments {
                display_comment(comment);
            }
        }
    }

    Ok(())
}

fn display_comment(comment: &Comment) {
    let timestamp = comment.created_at.format("%Y-%m-%d %H:%M");
    println!("### @{} - {}", comment.author, timestamp);
    println!();
    println!("{}", comment.body);
    println!();
    println!("{}", "-".repeat(40));
    println!();
}
