use ::opml::Outline;
use color_eyre::eyre::Result;
use indicatif::{ProgressBar, ProgressState, ProgressStyle};
use std::{fmt::Write, io, time::Duration};
use tokio::task::JoinHandle;

mod linkding;
mod opml;
mod persistence;
mod rss;
mod tui;

struct Feed {
    name: String,
    entries: Vec<rss::Entry>,
}

async fn fetch(feed: Outline, bar: ProgressBar) -> Result<Feed, anyhow::Error> {
    let f = Feed {
        name: feed.text.clone(),
        entries: match rss::get_rss(feed.xml_url.unwrap_or_else(|| {
            panic!(
                "{}",
                format!("feed {} does not have an xmlUrl", feed.text).to_string()
            )
        }))
        .await
        {
            Ok(e) => e,
            Err(r) => return Err(r),
        },
    };

    bar.inc(1);
    Ok(f)
}

async fn fetch_feeds(feed_files: Vec<Outline>, bar: ProgressBar) -> Vec<Feed> {
    let mut handles: Vec<JoinHandle<Result<Feed, anyhow::Error>>> = Vec::new();
    for feed in feed_files {
        let bar2 = bar.clone();
        let handle = tokio::spawn(async move { fetch(feed, bar2).await });
        handles.push(handle);
    }

    let mut feeds = Vec::with_capacity(handles.len());
    for handle in handles {
        let result = handle.await;
        match result {
            Ok(r) => feeds.push(r.unwrap()),
            Err(_) => {
                println!("! failed to fetch feed");
                continue;
            }
        }
    }

    return feeds
}

fn main() -> Result<()> {
    color_eyre::install()?;

    // MARK: load feeds
    let spinner = ProgressBar::new_spinner();
    spinner.enable_steady_tick(Duration::from_millis(120));
    spinner.set_message("Loading feeds");

    let feed_files = crate::opml::load_feeds();

    spinner.finish();

    let bar = ProgressBar::new(feed_files.len() as u64);
    bar.enable_steady_tick(Duration::from_millis(120));
    bar.set_style(
        ProgressStyle::with_template(
            "{spinner:.green} Fetching feeds [{elapsed_precise}] [{wide_bar:.white}] ({eta})",
        )
        .unwrap()
        .with_key("eta", |state: &ProgressState, w: &mut dyn Write| {
            write!(w, "{:.1}s", state.eta().as_secs_f64()).unwrap()
        })
        .progress_chars("#>-"),
    );

    let bar2 = bar.clone();
    let feeds = tokio::runtime::Runtime::new()?.block_on(fetch_feeds(feed_files, bar2));

    bar.finish();

    // MARK: run ui
    let mut quit_manually = false;
    'top: for feed in feeds {
        for (i, entry) in feed.entries.clone().into_iter().enumerate() {
            let mut read_entries: Vec<String> = persistence::load_persistence();

            if read_entries.contains(&entry.id.clone()) {
                continue;
            }

            match tui::run(feed.name.clone(), entry.clone(), i, feed.entries.len()) {
                true => {
                    read_entries.push(entry.id.clone());
                    persistence::save_persistence(read_entries);
                    continue;
                }
                false => {
                    quit_manually = true;
                    break 'top;
                }
            }
        }
    }

    if !quit_manually {
        println!("All caught up! Press <enter> to exit.");
        let mut t = String::new();
        let _ = io::stdin().read_line(&mut t);
    }

    Ok(())
}
