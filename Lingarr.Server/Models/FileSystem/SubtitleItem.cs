namespace Lingarr.Server.Models.FileSystem;

public class SubtitleItem
{
    /// <summary>
    /// Position
    /// </summary>
    public int Position { get; set; }

    /// <summary>
    /// Start time in milliseconds.
    /// </summary>
    public int StartTime { get; set; }

    /// <summary>
    /// End time in milliseconds.
    /// </summary>
    public int EndTime { get; set; }

    /// <summary>
    /// The raw subtitle string from the file
    /// May include formatting
    /// </summary>
    public List<string> Lines { get; set; }

    /// <summary>
    /// The plain-text string from the file
    /// Does not include formatting
    /// </summary>
    public List<string> PlaintextLines { get; set; }

    /// <summary>
    /// The translated subtitle line that
    /// May include formatting
    /// </summary>
    public List<string> TranslatedLines { get; set; }

    /// <summary>
    /// The empty constructor
    /// </summary>
    public SubtitleItem()
    {
        Lines = new List<string>();
        PlaintextLines = new List<string>();
        TranslatedLines = new List<string>();
    }
    
    /// <summary>
    /// True when this subtitle was detected as part of a per-syllable karaoke typesetting
    /// effect (many distinct short text fragments sharing one Style/Start/End) and should be
    /// left untranslated in the output rather than sent to a translation service.
    /// </summary>
    public bool ExcludeFromTranslation { get; set; }

    /// <summary>
    /// Contains the SSA dialogue information
    /// </summary>
    public SsaDialogue? SsaDialogue { get; set; }

    /// <summary>
    /// Contains the SSA format information
    /// </summary>
    public SsaFormat? SsaFormat { get; set; }

    public override string ToString()
    {
        var startTs = new TimeSpan(0, 0, 0, 0, StartTime);
        var endTs = new TimeSpan(0, 0, 0, 0, EndTime);

        var res = string.Format("{0} --> {1}: {2}", startTs.ToString("G"), endTs.ToString("G"),
            string.Join(Environment.NewLine, Lines));
        return res;
    }
}