from pathlib import Path
import sys, ipaddress
from urllib.parse import urlsplit
from playwright.sync_api import sync_playwright
url=sys.stdin.readline().strip()
with sync_playwright() as engine:
    browser=engine.chromium.launch(channel="msedge",headless=True,args=["--disable-background-networking","--no-proxy-server"])
    p=browser.new_page(viewport={"width":390,"height":844},is_mobile=True)
    link=url
    host=ipaddress.ip_address(urlsplit(url).hostname)
    assert host.is_private and not host.is_loopback and not host.is_unspecified
    assert link.startswith(f"http://{host}:")
    print(f"LAN browser host {host}")
    p.goto(link)
    p.get_by_text("已连接",exact=True).wait_for(timeout=8000)
    assert '#' not in p.url
    p.locator('textarea').fill("手机模拟消息 01")
    p.locator('form button').click()
    p.get_by_text("模拟回复中…",exact=True).wait_for(timeout=6000)
    p.locator('form button').click()
    p.get_by_text("模拟回复已停止",exact=True).wait_for(timeout=6000)
    p.locator('textarea').fill("手机模拟消息 02")
    p.locator('form button').click()
    p.get_by_text("模拟回复已完成。手机和电脑之间的连接正常。",exact=True).wait_for(timeout=9000)
    p.screenshot(path=Path(__file__).resolve().with_name("mobile-lan.png"))
    p.reload()
    p.get_by_text("手机模拟消息 02",exact=True).wait_for(timeout=6000)
    p.locator('#exit').click()
    p.get_by_text("未配对",exact=True).wait_for(timeout=6000)
    browser.close()
    print("Mobile view: pair, send, stop, finish, reload, exit passed")
