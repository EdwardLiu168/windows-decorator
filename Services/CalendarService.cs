using System.Globalization;
using System.Runtime.InteropServices;

namespace WindowsDecorator.Services;

/// <summary>
/// 77：本地日历与电量。阴历/节日全部本地计算不联网；
/// 电量走 GetSystemPowerStatus（笔记本充电状态/百分比）。
/// </summary>
public static class CalendarService
{
    private static readonly ChineseLunisolarCalendar Lunar = new();
    private static readonly string[] LunarMonths =
        { "正月", "二月", "三月", "四月", "五月", "六月",
          "七月", "八月", "九月", "十月", "冬月", "腊月" };
    private static readonly string[] WeekNames =
        { "星期日", "星期一", "星期二", "星期三", "星期四", "星期五", "星期六" };

    public static string WeekText(DateTime date) => WeekNames[(int)date.DayOfWeek];

    /// <summary>农历文本，如「冬月十三」「闰六月初一」；超出历法范围返回空。</summary>
    public static string LunarText(DateTime date)
    {
        try
        {
            var (month, day, isLeap) = LunarMonthDay(date);
            return (isLeap ? "闰" : "") + LunarMonths[month - 1] + LunarDayName(day);
        }
        catch { return ""; }
    }

    private static (int Month, int Day, bool IsLeap) LunarMonthDay(DateTime date)
    {
        var year = Lunar.GetYear(date);
        var monthIndex = Lunar.GetMonth(date); // 含闰月的序号 1..13
        var day = Lunar.GetDayOfMonth(date);
        var leapMonth = Lunar.GetLeapMonth(year); // 0=无闰月，否则闰月序号
        var isLeap = leapMonth > 0 && monthIndex == leapMonth;
        var month = leapMonth > 0 && monthIndex >= leapMonth
            ? monthIndex - 1 : monthIndex;
        return (month, day, isLeap);
    }

    private static string LunarDayName(int day)
    {
        string[] ones = { "", "一", "二", "三", "四", "五", "六", "七", "八", "九", "十" };
        return day switch
        {
            <= 10 => "初" + ones[day],
            < 20 => "十" + ones[day - 10],
            20 => "二十",
            < 30 => "廿" + ones[day - 20],
            _ => "三十",
        };
    }

    /// <summary>节日（阳历固定日 + 农历节日 + 清明/母亲节/父亲节），无节日返回空。</summary>
    public static string FestivalText(DateTime date)
    {
        var festivals = new List<string>();
        var solar = (date.Month, date.Day) switch
        {
            (1, 1) => "元旦",
            (2, 14) => "情人节",
            (3, 8) => "妇女节",
            (3, 12) => "植树节",
            (5, 1) => "劳动节",
            (5, 4) => "青年节",
            (6, 1) => "儿童节",
            (9, 10) => "教师节",
            (10, 1) => "国庆节",
            (12, 24) => "平安夜",
            (12, 25) => "圣诞节",
            _ => null,
        };
        if (solar is not null) festivals.Add(solar);
        // 清明：21 世纪公式 [Y*0.2422+4.81]-[Y/4]（Y 为年份后两位）
        var y = date.Year % 100;
        if (date.Month == 4 && date.Day == (int)(y * 0.2422 + 4.81) - y / 4)
            festivals.Add("清明节");
        if (date.Month == 5 && date.DayOfWeek == DayOfWeek.Sunday &&
            date.Day is > 7 and <= 14) festivals.Add("母亲节");
        if (date.Month == 6 && date.DayOfWeek == DayOfWeek.Sunday &&
            date.Day is > 14 and <= 21) festivals.Add("父亲节");

        try
        {
            var (month, day, isLeap) = LunarMonthDay(date);
            if (!isLeap)
            {
                var lunar = (month, day) switch
                {
                    (1, 1) => "春节",
                    (1, 15) => "元宵节",
                    (2, 2) => "龙抬头",
                    (5, 5) => "端午节",
                    (7, 7) => "七夕",
                    (8, 15) => "中秋节",
                    (9, 9) => "重阳节",
                    (12, 8) => "腊八节",
                    (12, 23) => "小年",
                    _ => null,
                };
                if (lunar is not null) festivals.Add(lunar);
                // 除夕：腊月最后一天（廿九或三十）
                if (month == 12)
                {
                    var year = Lunar.GetYear(date);
                    var leapMonth = Lunar.GetLeapMonth(year);
                    var monthIndex = leapMonth > 0 && leapMonth <= 12 ? 13 : 12;
                    if (day == Lunar.GetDaysInMonth(year, monthIndex))
                        festivals.Add("除夕");
                }
            }
        }
        catch { }
        return string.Join(" · ", festivals);
    }

    // ---------- 电量 ----------
    [StructLayout(LayoutKind.Sequential)]
    private struct SystemPowerStatus
    {
        public byte ACLineStatus;      // 0=电池 1=接通电源 255=未知
        public byte BatteryFlag;       // 1高 2低 4极低 8充电中 128无电池 255未知
        public byte BatteryLifePercent; // 0..100，255=未知
        public byte SystemStatusFlag;
        public uint BatteryLifeTime;
        public uint BatteryFullLifeTime;
    }

    [DllImport("kernel32.dll")]
    private static extern bool GetSystemPowerStatus(out SystemPowerStatus status);

    /// <summary>返回（是否有电池，电量百分比 0..100，是否接通电源）。
    /// 84 真因修复：原来用 BatteryFlag 的充电位（&amp;8）判插拔，笔记本插电
    /// 满电/限充时该位为 0，插拔都不触发通知。插拔必须看 ACLineStatus
    /// （1=接通电源，0=电池供电），这才是用户插/拔电源的动作。</summary>
    public static (bool HasBattery, int Percent, bool Charging) Battery()
    {
        try
        {
            if (!GetSystemPowerStatus(out var s)) return (false, 0, false);
            if (s.BatteryFlag == 128 || s.BatteryLifePercent == 255)
                return (false, 0, false);
            var plugged = s.ACLineStatus == 1 ||
                          (s.ACLineStatus == 255 && (s.BatteryFlag & 8) != 0);
            return (true, Math.Clamp((int)s.BatteryLifePercent, 0, 100), plugged);
        }
        catch { return (false, 0, false); }
    }
}
