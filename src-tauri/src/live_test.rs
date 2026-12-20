//! 联网冒烟测试，默认不跑：cargo test --lib live -- --ignored --nocapture

use std::sync::Arc;

use crate::appapi::AppApi;
use crate::util::{self, str_of};
use crate::{chapters, rank, webapi};

#[test]
#[ignore]
fn live_全链路() {
    let dir = std::env::temp_dir().join(format!("fanqie-live-{}", std::process::id()));
    util::init_root(dir.clone());
    // 设备注册走 i.snssdk.com，部分网络环境下握手会被掐断；有旧版已注册的设备就直接沿用
    if let Some(home) = std::env::var_os("HOME") {
        let old = std::path::Path::new(&home).join("Library/Application Support/fanqie-desktop/data/device.json");
        if old.exists() {
            std::fs::create_dir_all(dir.join("data")).unwrap();
            std::fs::copy(old, dir.join("data/device.json")).unwrap();
        }
    }
    tauri::async_runtime::block_on(async {
        let api = Arc::new(AppApi::new());

        let r = api.search_books("三体").await.expect("App 搜索");
        let books = r["books"].as_array().unwrap();
        assert!(!books.is_empty(), "搜索无结果");
        println!("搜索 {} 本，首本：{}", books.len(), books[0]["title"]);
        let book_id = str_of(&books[0]["id"]);

        let detail = webapi::get_book_detail(&book_id).await;
        println!("详情：{} / {}", detail["title"], detail["author"]);
        assert!(detail["title"].as_str().map_or(false, |s| !s.is_empty()));

        let chs = webapi::get_chapters(&book_id).await;
        let arr = chs.as_array().unwrap();
        assert!(arr.len() > 3, "目录为空");
        chapters::register_book(&book_id, arr.iter().map(|c| str_of(&c["id"])).collect());
        let first = str_of(&arr[0]["id"]);
        println!("目录 {} 章，首章 id={} {}", arr.len(), first, arr[0]["title"]);

        let ch = chapters::get_chapter(api.clone(), &first, false).await.expect("正文");
        println!("正文 {} 段，首段：{}", ch.para_idx.len(), ch.content.lines().next().unwrap_or(""));
        assert!(!ch.content.is_empty());
        // 第二章应已被预取进缓存
        let t = std::time::Instant::now();
        let second = str_of(&arr[1]["id"]);
        chapters::get_chapter(api.clone(), &second, false).await.expect("第二章");
        println!("第二章耗时 {:?}（预取命中应远小于 6s）", t.elapsed());

        let long = chapters::get_chapter(api.clone(), &str_of(&arr[10]["id"]), false).await.expect("第十一章");
        assert!(long.content.chars().count() > 200, "正文过短");
        println!("第十一章 {} 字", long.content.chars().count());

        let stats = api.comment_stats(&first, "").await.expect("段评统计");
        println!("段评统计 {} 段有评论", stats.as_object().unwrap().len());

        let tones = api.audio_tones(&book_id).await.expect("音色");
        println!("音色 {} 个", tones.as_array().unwrap().len());

        let rank = webapi::get_ranking("1_2_1141", 0).await;
        println!("排行 {} 本，首本：{}", rank["books"].as_array().unwrap().len(), rank["books"][0]["title"]);
        assert!(!rank["books"].as_array().unwrap().is_empty());
        let top = webapi::get_ranking("top", 0).await;
        println!("巅峰榜 {} 本", top["books"].as_array().unwrap().len());
        println!("表情 {} 个", webapi::get_emojis().await.as_object().unwrap().len());
        println!("网页搜索兜底 {} 本", webapi::search("三体", 0).await["books"].as_array().unwrap().len());
    });
    let _ = std::fs::remove_dir_all(dir);
}

/// 首页 App 侧榜单：cargo test --lib live_榜单 -- --ignored --nocapture
#[test]
#[ignore]
fn live_榜单() {
    tauri::async_runtime::block_on(async {
        for meta in rank::get_rank_boards().as_array().unwrap() {
            let id = str_of(&meta["id"]);
            let r = rank::get_rank_board(&id).await;
            let books = r["books"].as_array().unwrap();
            println!("{} {}（{}）{} 本，前三：{} / {} / {}，首本在读 {}", id, r["name"], r["desc"], books.len(), r["books"][0]["title"], r["books"][1]["title"], r["books"][2]["title"], r["books"][0]["readCount"]);
            assert!(!books.is_empty(), "{id} 榜为空");
        }
        // 同一榜连拉两次是否换出新书：换一批没移植就是因为这里总是相同
        let ids = |v: &serde_json::Value| v["books"].as_array().unwrap().iter().map(|b| str_of(&b["id"])).collect::<Vec<_>>();
        let a = ids(&rank::get_rank_board("recommend").await);
        let b = ids(&rank::get_rank_board("recommend").await);
        println!("推荐榜连拉两次相同：{}", a == b);
    });
}

/// 书城频道与版块子榜：cargo test --lib live_书城频道 -- --ignored --nocapture
#[test]
#[ignore]
fn live_书城频道() {
    let api = AppApi::new();
    tauri::async_runtime::block_on(async {
        for (tab, name) in [(11, "经典"), (12, "知识"), (5, "听书"), (9, "漫画"), (3, "最新上架")] {
            let sections = rank::get_channel(&api, tab).await.expect("频道");
            let list = sections.as_array().unwrap();
            assert!(!list.is_empty(), "{name} 频道没有版块");
            for s in list {
                println!("{name} · {} {} 本，子榜 {}", s["name"], s["books"].as_array().unwrap().len(), s["ranks"]);
            }
        }
        // 漫画排行榜的子榜要各不相同，签名请求才分得开
        let comic = rank::get_channel(&api, 9).await.unwrap();
        let cell = comic.as_array().unwrap().iter().find(|s| !s["ranks"].as_array().unwrap().is_empty()).expect("漫画排行榜");
        let ids = |v: serde_json::Value| v.as_array().unwrap().iter().map(|b| str_of(&b["id"])).collect::<Vec<_>>();
        let a = ids(rank::get_channel_rank(&api, 9, &str_of(&cell["id"]), 159).await.unwrap());
        let b = ids(rank::get_channel_rank(&api, 9, &str_of(&cell["id"]), 160).await.unwrap());
        println!("漫画推荐榜 {} 本，男生榜 {} 本", a.len(), b.len());
        assert!(!a.is_empty() && a != b, "漫画子榜没有区分开");
    });
}

/// 需要已登录：复制正式数据目录里的 account.json 到临时目录再测，不碰原文件
#[test]
#[ignore]
fn live_阅读历史() {
    let Some(home) = std::env::var_os("HOME") else { return };
    let src = std::path::Path::new(&home).join("Library/Application Support/com.fanqie.desktop/data/account.json");
    if !src.exists() {
        println!("没有登录过的账号，跳过");
        return;
    }
    let dir = std::env::temp_dir().join(format!("fanqie-live-history-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("data")).unwrap();
    std::fs::copy(src, dir.join("data/account.json")).unwrap();
    util::init_root(dir.clone());
    tauri::async_runtime::block_on(async {
        let shelf = crate::account::get_cloud_shelf().await.expect("云书架");
        let shelf_ids: std::collections::HashSet<String> = shelf.as_array().unwrap().iter().map(|i| str_of(&i["book"]["id"])).collect();
        let hist = crate::account::get_read_history().await.expect("阅读历史");
        let list = hist.as_array().unwrap();
        let off_shelf = list.iter().filter(|i| !shelf_ids.contains(&str_of(&i["book"]["id"]))).count();
        let cover_only = list.iter().filter(|i| str_of(&i["lastReadChapterId"]).is_empty()).count();
        let untitled = list.iter().filter(|i| str_of(&i["book"]["title"]).is_empty()).count();
        println!("书架 {} 本；历史 {} 本，其中不在书架 {off_shelf}、书封页 {cover_only}、缺书名 {untitled}", shelf_ids.len(), list.len());
        for i in list.iter().take(5) {
            println!("  {} | {} | {}", i["book"]["title"], i["lastReadChapterTitle"], i["updatedAt"]);
        }
        let times: Vec<String> = list.iter().map(|i| str_of(&i["updatedAt"])).collect();
        assert!(times.windows(2).all(|w| w[0] >= w[1]), "历史没按阅读时间倒序");
        assert!(!list.is_empty() && untitled == 0);
    });
    let _ = std::fs::remove_dir_all(dir);
}

/// #18：匿名设备约 4 分钟没请求播放地址就永久拿不到地址，长章节听完接下一章必然撞上。
/// 要等 250 秒：cargo test --lib live_听书长章节 -- --ignored --nocapture
#[test]
#[ignore]
fn live_听书长章节() {
    let dir = std::env::temp_dir().join(format!("fanqie-live-audio-{}", std::process::id()));
    util::init_root(dir.clone());
    tauri::async_runtime::block_on(async {
        let api = Arc::new(AppApi::new());
        let r = api.search_books("三体").await.expect("搜索");
        let book_id = str_of(&r["books"][0]["id"]);
        let chs = webapi::get_chapters(&book_id).await;
        let tones = api.audio_tones(&book_id).await.expect("音色");
        let tone = tones.as_array().unwrap().iter().find(|t| t["kind"] == "tts").map(|t| str_of(&t["key"])).expect("AI 音色");
        api.audio_play_info(&str_of(&chs[3]["id"]), &tone).await.expect("第一章播放地址");
        tokio::time::sleep(std::time::Duration::from_secs(250)).await;
        api.audio_play_info(&str_of(&chs[4]["id"]), &tone).await.expect("4 分钟后下一章播放地址");
    });
    let _ = std::fs::remove_dir_all(dir);
}

// #27：计数正常时也要验证列表能实际读到评论。
#[test]
#[ignore]
fn live_段评列表() {
    tauri::async_runtime::block_on(async {
        let api = AppApi::new();
        let item = "7654999479187145278";
        let book = "7639391579949517886";
        let stats = api.comment_stats(item, "").await.expect("段评统计");
        let (idx, _) = stats.as_object().unwrap().iter()
            .max_by_key(|(_, count)| count.as_u64()).expect("章节应有段评");
        let para = idx.parse().unwrap();
        for sort in [1, 3] {
            let page = api.comment_list(item, book, para, "", sort, "").await.expect("段评列表");
            assert!(util::truthy(&page["comments"][0]["id"]), "段落 {para} 排序 {sort} 未返回评论");
        }
    });
}

/// 在使用自定义根证书的网络中运行：cargo test --lib live_web_tls -- --ignored
/// 只验证官网请求能通过 TLS 握手并收到 HTTP 响应，书页内容由全链路测试验证。
#[test]
#[ignore]
fn live_web_tls() {
    tauri::async_runtime::block_on(async {
        webapi::web_request("/").await.expect("官网 HTTPS 请求失败");
    });
}
