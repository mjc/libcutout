import Toybox.Application;
import Toybox.Attention;
import Toybox.Communications;
import Toybox.Graphics;
import Toybox.Lang;
import Toybox.System;
import Toybox.Time;
import Toybox.Timer;
import Toybox.WatchUi;

class CutoutApp extends Application.AppBase {
    var _timer;
    var _alertExpiresAt = 0;
    var _alertReceivedAt = 0;
    var _rideExpiresAt = 0;

    function initialize() {
        AppBase.initialize();
        Application.Storage.setValue("rideSession", null);
        Application.Storage.setValue("connected", false);
        Application.Storage.setValue("fresh", false);
        Application.Storage.setValue("speed", null);
        Application.Storage.setValue("speedUnit", "mph");
        Application.Storage.setValue("battery", null);
        Application.Storage.setValue("headroom", null);
        Application.Storage.setValue("alert", null);
        Application.Storage.setValue("receivedAt", null);
        Application.Storage.setValue("rideExpiresAt", 0);
        Communications.registerForPhoneAppMessages(method(:onPhoneMessage));
        _timer = new Timer.Timer();
        _timer.start(method(:onTimer), 500, true);
    }

    function getInitialView() {
        return [ new CutoutView(), new CutoutDelegate() ];
    }

    function onPhoneMessage(message as Communications.PhoneAppMessage) as Void {
        var data = message.data;
        if (!(data instanceof Lang.Dictionary)) {
            return;
        }
        var messageType = data.get("type");
        if ("alert".equals(messageType)) {
            var rideSession = data.get("rideSession");
            var currentSession = Application.Storage.getValue("rideSession");
            if (!(rideSession instanceof Lang.String) || currentSession == null ||
                !rideSession.equals(currentSession) || Application.Storage.getValue("connected") != true) {
                return;
            }
            var alert = data.get("alert");
            var createdAtSeconds = data.get("createdAtEpochSeconds");
            var nowEpochSeconds = Time.now().value().toLong();
            var ageSeconds = createdAtSeconds == null ? null : nowEpochSeconds - createdAtSeconds.toLong();
            if (alert != null && ageSeconds != null && ageSeconds >= -5 && ageSeconds <= 5) {
                var effectiveAge = ageSeconds < 0 ? 0 : ageSeconds;
                var remainingAlertMs = 4000 - effectiveAge * 1000;
                if (remainingAlertMs < 1000) {
                    remainingAlertMs = 1000;
                }
                Application.Storage.setValue("alert", alert);
                _alertReceivedAt = System.getTimer();
                _alertExpiresAt = _alertReceivedAt.toLong() + remainingAlertMs;
                Attention.vibrate([ new Attention.VibeProfile(60, 450) ]);
                WatchUi.requestUpdate();
            }
            return;
        }
        if (!"ride".equals(messageType)) {
            return;
        }
        var rideSession = data.get("rideSession");
        var previousSession = Application.Storage.getValue("rideSession");
        if (data.get("connected") != true || rideSession == null || !rideSession.equals(previousSession)) {
            Application.Storage.setValue("alert", null);
            _alertExpiresAt = 0;
        }
        Application.Storage.setValue("rideSession", rideSession);
        Application.Storage.setValue("connected", data.get("connected"));
        var publishedAtMsValue = data.get("publishedAtEpochMs");
        var publishedAtSecondsValue = data.get("publishedAtEpochSeconds");
        var validUntilMsValue = data.get("validUntilEpochMs");
        var nowEpochSeconds = Time.now().value().toLong();
        // Android sends epoch milliseconds as 64-bit integers. A Number alone
        // cannot hold them. Connect IQ can decode the seconds field at either width.
        var hasDeadline = publishedAtMsValue instanceof Lang.Long &&
            validUntilMsValue instanceof Lang.Long &&
            (publishedAtSecondsValue instanceof Lang.Long || publishedAtSecondsValue instanceof Lang.Number);
        var publishedAtMs = hasDeadline ? publishedAtMsValue.toLong() : 0;
        var publishedAtSeconds = hasDeadline ? publishedAtSecondsValue.toLong() : 0;
        var validUntilMs = hasDeadline ? validUntilMsValue.toLong() : 0;
        var ageSeconds = hasDeadline ? nowEpochSeconds - publishedAtSeconds : 0;
        // Epoch seconds are the watch clock's available precision. Keep the
        // existing +/-2 second skew window and require the millisecond timestamp
        // to agree with its companion seconds value.
        var timestampsValid = hasDeadline && publishedAtMs > 0 && validUntilMs > publishedAtMs &&
            publishedAtMs / 1000 == publishedAtSeconds &&
            validUntilMs - publishedAtMs <= 2000 && ageSeconds >= -2 && ageSeconds <= 2;
        // Treat the current second as its latest possible millisecond so clock
        // truncation cannot extend a Rust deadline past its actual expiry.
        var nowEpochMsUpperBound = (nowEpochSeconds + 1) * 1000 - 1;
        var remainingMs = timestampsValid && validUntilMs > nowEpochMsUpperBound ?
            validUntilMs - nowEpochMsUpperBound : 0;
        if (remainingMs > 1000) {
            remainingMs = 1000;
        }
        // Messages without a complete Rust validity window are explicitly stale;
        // no legacy one-second renewal is allowed.
        var fresh = data.get("connected") == true && data.get("fresh") == true &&
            timestampsValid && remainingMs > 0;
        if (!fresh) {
            remainingMs = 0;
        }
        var rawSpeedUnit = data.get("speedUnit");
        var speedUnit = "mph";
        if (rawSpeedUnit instanceof Lang.String && rawSpeedUnit.length() > 0) {
            speedUnit = rawSpeedUnit;
        }
        Application.Storage.setValue("fresh", fresh);
        Application.Storage.setValue("speed", fresh ? data.get("speed") : null);
        Application.Storage.setValue("speedUnit", speedUnit);
        Application.Storage.setValue("battery", fresh ? data.get("battery") : null);
        Application.Storage.setValue("headroom", fresh ? data.get("headroom") : null);
        Application.Storage.setValue("receivedAt", System.getTimer());
        _rideExpiresAt = fresh ? System.getTimer().toLong() + remainingMs : 0;
        Application.Storage.setValue("rideExpiresAt", _rideExpiresAt);
        WatchUi.requestUpdate();
    }

    function onTimer() as Void {
        var receivedAt = Application.Storage.getValue("receivedAt");
        var now = System.getTimer();
        // Timer rollover fails closed instead of retaining a frame until the next wrap.
        if (receivedAt == null || _rideExpiresAt == 0 || now < receivedAt || now >= _rideExpiresAt) {
            Application.Storage.setValue("fresh", false);
            Application.Storage.setValue("speed", null);
            Application.Storage.setValue("battery", null);
            Application.Storage.setValue("headroom", null);
        }
        if (_alertExpiresAt != 0 && (now < _alertReceivedAt || now >= _alertExpiresAt)) {
            Application.Storage.setValue("alert", null);
            _alertExpiresAt = 0;
        }
        WatchUi.requestUpdate();
    }
}

class CutoutView extends WatchUi.View {
    function onUpdate(dc as Graphics.Dc) as Void {
        var connected = Application.Storage.getValue("connected");
        var fresh = Application.Storage.getValue("fresh");
        var now = System.getTimer();
        var rideExpiresAt = Application.Storage.getValue("rideExpiresAt");
        var receivedAt = Application.Storage.getValue("receivedAt");
        var live = receivedAt != null && now >= receivedAt && connected == true && fresh == true && rideExpiresAt != null &&
            rideExpiresAt.toLong() != 0 && now < rideExpiresAt.toLong();
        var status = live ? "LIVE RIDE" : (connected == true ? "STALE" : "DISCONNECTED");
        var speed = live ? Application.Storage.getValue("speed") : null;
        var rawSpeedUnit = Application.Storage.getValue("speedUnit");
        var speedUnit = "mph";
        if (rawSpeedUnit instanceof Lang.String && rawSpeedUnit.length() > 0) {
            speedUnit = rawSpeedUnit;
        }
        var battery = live ? Application.Storage.getValue("battery") : null;
        var alert = Application.Storage.getValue("alert");
        var headroom = live ? Application.Storage.getValue("headroom") : null;
        dc.setColor(Graphics.COLOR_WHITE, Graphics.COLOR_BLACK);
        dc.clear();
        dc.drawText(dc.getWidth() / 2, 12, Graphics.FONT_SMALL, status, Graphics.TEXT_JUSTIFY_CENTER);
        dc.drawText(dc.getWidth() / 2, dc.getHeight() / 2 - 28, Graphics.FONT_LARGE,
            speed == null ? "-- " + speedUnit : speed.format("%.0f") + " " + speedUnit, Graphics.TEXT_JUSTIFY_CENTER);
        dc.setColor(Graphics.COLOR_GREEN, Graphics.COLOR_BLACK);
        dc.drawText(dc.getWidth() / 2, dc.getHeight() / 2 + 16,
            Graphics.FONT_SMALL, battery == null ? "--% battery" : battery.toString() + "% battery", Graphics.TEXT_JUSTIFY_CENTER);
        dc.setColor(Graphics.COLOR_LT_GRAY, Graphics.COLOR_BLACK);
        dc.drawText(dc.getWidth() / 2, dc.getHeight() / 2 + 38,
            Graphics.FONT_SMALL, headroom == null ? "-- margin" : headroom.toString() + "% margin", Graphics.TEXT_JUSTIFY_CENTER);
        if (alert != null) {
            dc.setColor(Graphics.COLOR_RED, Graphics.COLOR_BLACK);
            dc.drawText(dc.getWidth() / 2, dc.getHeight() - 20,
                Graphics.FONT_XTINY, alert.toString(), Graphics.TEXT_JUSTIFY_CENTER);
        }
    }
}

class CutoutDelegate extends WatchUi.BehaviorDelegate {
    function initialize() {
        BehaviorDelegate.initialize();
    }
}
