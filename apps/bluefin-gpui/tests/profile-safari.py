"""Test the shipped website with a fresh, isolated Safari automation window."""
import secrets
from selenium import webdriver
from selenium.webdriver.common.by import By
from selenium.webdriver.support.ui import WebDriverWait

with webdriver.Safari() as browser:
    wait = WebDriverWait(browser, 45)
    def find(selector):
        return wait.until(lambda driver: driver.find_element(By.CSS_SELECTOR, selector))
    def unlock(value, new=False):
        if new and find('#passphrase').is_displayed():
            find('#passphrase').click()
        else:
            find('#unlock').click()
        find('#phrase').send_keys(value)
        if new:
            find('#repeat').send_keys(value)
        find('#phrase-submit').click()
    browser.get('https://bluefin.mov/')
    find('#desktop').click()
    assert find('#desktop-file').get_attribute('href').endswith('/desktop.bin')
    find('#install-guide .done').click()
    secret = secrets.token_hex(20)
    unlock(secret, True)
    find('body > canvas')
    browser.execute_script("bluefinPreferences.setItem('bluefin.gpui.qa', 'roundtrip')")
    wait.until(lambda d: d.execute_script("return JSON.parse(localStorage.getItem('bluefin.browser.v1')).ciphertext.length > 52"))
    browser.refresh()
    unlock(secret)
    find('body > canvas')
    assert browser.execute_script("return bluefinPreferences.getItem('bluefin.gpui.qa')") == 'roundtrip'
    print('Safari',browser.capabilities['browserVersion'],'unlocked and reopened the encrypted web player')
